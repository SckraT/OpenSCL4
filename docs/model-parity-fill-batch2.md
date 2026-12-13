# Заполнение паритета batch 2: восемь single-state моделей

**Фаза:** 0.2 плана дедупликации ([#312](https://github.com/SckraT/OpenSCL4/issues/312), план §2).
**База:** `origin/master` `029fab46f32ec0a71fab14283e57a223a31c8465` (после заполнения A3954).
**Ветка:** `codex/parity-fill-batch2`, worktree `D:\OpenSCL4-wt\parity-fill-batch2`,
`CARGO_TARGET_DIR=D:\OpenSCL4-target\parity-fill-batch2`.
**Дата прогона:** 2026-12-12.

Этот документ — второй пример заполнения модели/семейства в
[`model-parity-surfaces.json`](model-parity-surfaces.json) по правилам
[гейта паритета](dedup-parity-gate.md), после
[примера A3954](model-parity-fill-a3954.md). В отличие от A3954 здесь взята не одна модель, а
восемь single-state моделей с общими семейными тестами: у каждой 11–16 клеток `unknown`, и почти
все они подтверждаются одними и теми же поверхностями пилота и CLI, но собственными виртуальными
responder'ами каждой модели.

## 1. Задача и границы

Заполнить клетки `desktop-pilot` и `cli` восьми моделей, для которых уже есть (или добавляется
test-only) доказательство доступности возможности. Не трогать `missing`/`exception`, не добавлять
исключений без owner-approved id, не менять правила гейта, продуктовый код и строки других
моделей. `release-desktop` в этой работе не менялся.

| Модель  | Семейство         | Возможностей | Заполнено | Осталось `unknown` | `missing` |
| ------- | ----------------- | -----------: | --------: | -----------------: | --------: |
| `A3004` | `singleState`     |           11 |         9 |                  2 |         2 |
| `A3005` | `singleWithPeers` |           13 |        12 |                  2 |         2 |
| `A3033` | `singleState`     |           11 |        10 |                  2 |         2 |
| `A3027` | `singleState`     |           13 |        14 |                  2 |         2 |
| `A3028` | `singleState`     |           13 |        12 |                  4 |         2 |
| `A3029` | `singleState`     |           13 |        12 |                  4 |         2 |
| `A3030` | `singleState`     |           13 |        14 |                  2 |         2 |
| `A3116` | `specialized`     |           13 |        11 |                  3 |         0 |

Итого **94 клетки** (46 `desktop-pilot` + 48 `cli`) и 35 оставшихся клеток на этих моделях (15
`isCharging`, 4 `autoPowerOff` у A3028/A3029, 2 клетки пользовательской кривой A3116 на пилоте и
14 `missing` `presetEqualizerProfile`).

## 2. Методика

1. Список пробелов: `python scripts/model_parity_surfaces.py --report --json`, фильтр по восьми
   кодам и статусам `unknown`/`missing`. До работы: 11 `unknown` у A3004, 14 у A3005 и A3116,
   12 у A3033, 16 у A3027/A3028/A3029/A3030 (плюс `missing` `presetEqualizerProfile` там, где он
   есть).
2. **CLI** (`cli/tests/device.rs`, поверхность `openscl4 device`). Существующие тесты называют
   только некоторые модели, поэтому добавлены три test-only characterization-теста, каждый из
   которых перечисляет модель и её собственные id/значения:
    - список доступного каталога и чтение подтверждённых information-строк
      (`batteryLevel`, `firmwareVersion`, `isCharging` у A3116);
    - запись и подтверждение свежим чтением режимов и настроек (`ambientSoundMode`,
      `noiseCancelingMode`, `wearingDetection`, `autoPowerOff`, `volume`, acknowledged `powerOff`) и
      чтение read-only `dualConnections` у A3005;
    - пользовательская кривая equalizer: модель сама сохраняет профиль `+Parity` из записанных
      band-значений и читает его обратно по имени (у A3116 — его nine-band whole-decibel шкала).
      Каждой модели добавлен демо-адрес в `add_demo`, поэтому тесты открывают её собственный
      виртуальный responder, а не общий fixture.
3. **`desktop-pilot`** (`desktop/src/pilot/*`). Один существующий тест уже называет A3116 в окне
   пилота и подтверждает его страницы Power/Comfort; для остальных добавлены четыре test-only
   теста в модулях пилота, повторяющие существующие паттерны `app_eq`/`app_modes`/`app_settings`:
    - `app_wiring` — батарея Overview и прошивка About каждой модели: состояния берутся из
      виртуальной сессии, публикуются в headless-окно тем же `publish_for_test`, что и в
      A3954-тестах, и сверяются с точными значениями responder'а;
    - `app_eq` — подтверждённая кривая и пользовательская правка (`EqState::available`,
      `read_only`, `custom_equalizer_curve_writable`, совпадение показанных band-значений);
    - `app_modes` — страница Sound modes ambient-семейства: общий порядок плиток, выбранный
      подтверждённый режим и select подтверждённого sub-mode (`noiseCancelingMode`);
    - `app_settings` — те же каталог-в-страницы правила, из которых строятся страницы пилота:
      `catalog_groups`/`page_groups` публикуют `dualConnections` и `autoPowerOff` A3005 и
      `wearingDetection` у A3033/A3027/A3030.
4. Честность: на модульных поверхностях записан только `test:` (существующий или новый
   test-only); `source:` не использовался как замена проверке. Доказательства не переносились
   между моделями: каждый тест называет модель и её собственные значения, а там, где responder
   семейства не подтверждает запись (legacy ordered workaround A3027-семейства), страница
   проверяется в подтверждённом sub-mode через `with_ambient_mode`, а не выдуманным write'ом.
   Продукт не менялся.
5. Записи `missing`/`exception` и 35 клеток без доказательства не менялись: неопределённость по
   правилам гейта остаётся `unknown`, а не превращается в исключение.

## 3. Что заполнено

### 3.1 `cli` (48 клеток)

| Возможности                       | Модели                                                                                          | Доказательство                                                                                                                      |
| --------------------------------- | ----------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------- |
| `batteryLevel`, `firmwareVersion` | все восемь                                                                                      | `test:cli/tests/device.rs::the_single_state_families_list_and_read_their_confirmed_information` (точные `80 %`/`100 %` и версии)    |
| `isCharging`                      | `A3116`                                                                                         | тот же тест (подтверждённый `NotCharging`)                                                                                          |
| `ambientSoundMode`                | `A3004`, `A3027`, `A3028`, `A3029`, `A3030`                                                     | `test:cli/tests/device.rs::the_single_state_families_write_and_confirm_their_controls` (`Transparency` подтверждён свежим чтением)  |
| `noiseCancelingMode`              | `A3027`, `A3028`, `A3029`, `A3030`                                                              | тот же тест (`Indoor` подтверждён)                                                                                                  |
| `wearingDetection`                | `A3033`, `A3027`, `A3030`                                                                       | тот же тест (`false` подтверждён)                                                                                                   |
| `autoPowerOff`                    | `A3005`                                                                                         | тот же тест (`30m` подтверждён)                                                                                                     |
| `dualConnections`                 | `A3005`                                                                                         | тот же тест (подтверждённое `true` читается)                                                                                        |
| `volume`                          | `A3116`                                                                                         | тот же тест (`5` подтверждён)                                                                                                       |
| `powerOff`                        | `A3116`                                                                                         | тот же тест (`accepted (acknowledged)`)                                                                                             |
| `customEqualizerProfile`          | все восемь                                                                                      | `test:cli/tests/device.rs::the_single_state_families_keep_their_custom_equalizer_profiles` (сохранённый `Parity` читается по имени) |
| `volumeAdjustments`               | `A3004`, `A3005`, `A3033`, `A3027`, `A3028`, `A3029`, `A3030` (у `A3116` был `verified` раньше) | тот же тест (band-значения записаны и прочитаны обратно в шкале модели)                                                             |

### 3.2 `desktop-pilot` (46 клеток)

| Возможности                                   | Модели                                                        | Доказательство                                                                                                                                                                |
| --------------------------------------------- | ------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `batteryLevel`, `firmwareVersion`             | все восемь                                                    | `test:desktop/src/pilot/app_wiring.rs::the_single_state_families_publish_their_confirmed_battery_and_firmware` (плитка Overview и строка About с точными значениями модели)   |
| `customEqualizerProfile`, `volumeAdjustments` | `A3004`, `A3005`, `A3033`, `A3027`, `A3028`, `A3029`, `A3030` | `test:desktop/src/pilot/app_eq.rs::the_single_state_families_show_and_can_edit_their_confirmed_curve` (подтверждённая кривая, пользовательская правка, custom preset)         |
| `ambientSoundMode`                            | `A3027`, `A3028`, `A3029`, `A3030`                            | `test:desktop/src/pilot/app_modes.rs::the_legacy_ambient_family_page_offers_the_confirmed_modes_and_sub_mode` (общий порядок плиток и подтверждённый режим)                   |
| `noiseCancelingMode`                          | `A3027`, `A3028`, `A3029`, `A3030`                            | тот же тест (select подтверждённого sub-mode с индексом модели)                                                                                                               |
| `wearingDetection`                            | `A3033`, `A3027`, `A3030`                                     | `test:desktop/src/pilot/app_settings.rs::the_single_state_families_publish_their_comfort_power_and_connection_pages` (строка на странице Comfort)                             |
| `dualConnections`, `autoPowerOff`             | `A3005`                                                       | тот же тест (страницы Connections и Power)                                                                                                                                    |
| `volume`, `powerOff`, `autoPowerOff`          | `A3116`                                                       | `test:desktop/src/pilot/app_wiring.rs::the_light_and_prompt_families_show_their_own_settings` (существующий тест: Range volume, Action powerOff, duration-table autoPowerOff) |

Отдельно: `ambientSoundMode` A3004 на `desktop-pilot` был `verified` до этой работы
(`test:desktop/src/pilot/app_modes.rs::every_remaining_ambient_contract_has_one_fixture_on_the_page`),
поэтому в 94 клетки не входит.

Новые тесты — только доказательство существующего поведения (characterization): продукт не
менялся, гейт не ослаблялся, все тесты зелёные на текущем коде.

## 4. Что осталось и почему

На восьми моделях осталось **35 клеток**: 21 `unknown` и 14 `missing` (по 2 у семи моделей без
core-таблицы пресетов; у A3116 `missing` нет).

| Строки                                        | Поверхности                                                                    | Клеток | Причина                                                                                                                                                                                                                                                                                                                                                                                                                   |
| --------------------------------------------- | ------------------------------------------------------------------------------ | -----: | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `isCharging`                                  | все восемь на `desktop-pilot`; семь (кроме A3116) ещё и на `cli`               |     15 | Семь single-state декодеров ставят `battery_charging: None` (`core/crates/models/src/a3004.rs`, `a3005.rs`, `a3027.rs`, `a3028.rs`, `a3033.rs`). У A3116 поле декодируется (`a3116.rs`), но пилот его не публикует: `publish_confirmed` рисует только батареи и прошивку. CLI показывает `isCharging` только у A3116. Нужна продуктовая работа (декодировать поле и/или показать его в пилоте) либо исключение владельца. |
| `autoPowerOff`                                | `A3028`, `A3029`, обе модульные поверхности                                    |      4 | В legacy `demoSettings` настройка есть, но модульный каталог не выставляет для этих моделей ни одного session-команды: CLI отвечает `unsupported setting for A3028 (no session command exposes it)`. Нужен модуль/команда в ядре или решение владельца.                                                                                                                                                                   |
| `customEqualizerProfile`, `volumeAdjustments` | `A3116`, `desktop-pilot`                                                       |      2 | Девятиполосная whole-decibel шкала A3116 не имеет видимого band-layout в desktop-клиенте (`desktop/src/equalizer.rs::core_equalizer` возвращает `None`), поэтому страница Equalizer пилота не рисует кривую; CLI обе клетки подтверждает. Нужна раскладка шкалы на странице пилота или решение владельца.                                                                                                                 |
| `presetEqualizerProfile`                      | `A3004`, `A3005`, `A3033`, `A3027`, `A3028`, `A3029`, `A3030`, обе поверхности |     14 | Остаётся `missing`: причина уже записана — «No core table exists for `presetEqualizerProfile`». Не менялась.                                                                                                                                                                                                                                                                                                              |

На момент этого batch эти клетки **не** превращены в `exception`: owner-approved id для них
тогда не было, а неопределённость по правилам гейта — `unknown`, не исключение. Позже, решением
владельца #372 (2026-12-13), `autoPowerOff` A3028/A3029 записан как `EXC-009`: четыре клетки
остаются исключением до захвата 67-байтного состояния на модульной поверхности.

## 5. Готовность гейта до и после

| Метрика                             | До (база `029fab46f`) |        После batch 2 |         Δ |
| ----------------------------------- | --------------------: | -------------------: | --------: |
| `verified`                          |                  1550 |                 1644 |       +94 |
| `exception`                         |                   126 |                  126 |         0 |
| `missing`                           |                   113 |                  113 |         0 |
| `unknown`                           |                  1614 |                 1520 |       −94 |
| Готовность (`verified`+`exception`) |  1676 / 3403 = 49,3 % | 1770 / 3403 = 52,0 % | +2,7 п.п. |

По поверхностям:

| Поверхность     | До (verified / unknown) | После (verified / unknown) |
| --------------- | ----------------------: | -------------------------: |
| `desktop-pilot` |               213 / 799 |                  259 / 753 |
| `cli`           |               203 / 815 |                  251 / 767 |

`--check` остаётся **красным**: 1633 блокирующих строки вместо 1727. Это ожидаемо — гейт
закрывают parity-работа R1–R8/Ф0 по всем 40 моделям, а не один PR по восьми моделям.

## 6. Проверки

```sh
python -m unittest discover -s scripts/tests -v
python scripts/model_parity_surfaces.py --report
python scripts/model_parity_surfaces.py --check   # намеренно красный: 1633 строки
prettier --check docs/*.md
CARGO_TARGET_DIR=... cargo fmt --all --check
CARGO_TARGET_DIR=... cargo test --locked -p openscq30-cli --test device
CARGO_TARGET_DIR=... cargo test --locked -p openscq30-lib -p openscq30-desktop
CARGO_TARGET_DIR=... cargo clippy --locked -p openscq30-lib -p openscq30-desktop -p openscq30-cli --all-targets -- -D warnings
CARGO_TARGET_DIR=... cargo build --locked -p openscq30-desktop --bin openscl4
```

Результаты прогона на этой ветке:

| Команда                                                                                                     | Результат                                                                                                                                 |
| ----------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------- |
| `python -m unittest discover -s scripts/tests -v`                                                           | OK, 111 тестов                                                                                                                            |
| `python scripts/model_parity_surfaces.py --report`                                                          | 1644 `verified`, 126 `exception`, 113 `missing`, 1520 `unknown`; готовность 52,0 %                                                        |
| `python scripts/model_parity_surfaces.py --check`                                                           | exit 1 — 1633 блокирующих строки, это ожидаемо                                                                                            |
| `prettier --check docs/*.md`                                                                                | новый документ и `dedup-baseline.md` чисты на LF-копиях; `dedup-parity-gate.md` падает на том же pre-existing JSON-примере, что и на базе |
| `cargo fmt --all --check`                                                                                   | OK                                                                                                                                        |
| `cargo test --locked -p openscq30-cli --test device`                                                        | 39 passed, 0 failed                                                                                                                       |
| `cargo test --locked -p openscq30-lib -p openscq30-desktop`                                                 | 867 passed, 0 failed, 2 ignored                                                                                                           |
| `cargo clippy --locked -p openscq30-lib -p openscq30-desktop -p openscq30-cli --all-targets -- -D warnings` | OK, предупреждений нет                                                                                                                    |
| `cargo build --locked -p openscq30-desktop --bin openscl4`                                                  | OK                                                                                                                                        |

Новые тесты зелёные на текущем коде: это characterization-тесты существующего поведения, продукт
не менялся. По CRLF: рабочее дерево Windows использует `core.autocrlf=true`, поэтому локальный
`prettier --check docs/*.md` ругается на переводы строк; проверка на LF-копиях, как в baseline,
показывает те же четыре pre-existing файла, что и на базе, — этим PR форматирование не ухудшено.

## 7. Что требует продукта или владельца

- `isCharging` — декодировать флаг зарядки у семи single-state семейств и/или показать его в окне
  пилота; сейчас пилот не публикует `battery_charging` ни для одной модели, а CLI — только для
  A3116.
- `autoPowerOff` A3028/A3029 — session-команда/модуль в ядре для этих двух моделей (сейчас каталог
  её не выставляет) или owner-approved исключение.
- `customEqualizerProfile`/`volumeAdjustments` A3116 на пилоте — видимая раскладка nine-band
  whole-decibel шкалы на странице Equalizer или решение владельца, что CLI-поверхности достаточно.
- `presetEqualizerProfile` — core-таблица пресетов (как и было в отчёте гейта).

## 8. Ссылки

- [Гейт паритета](dedup-parity-gate.md) · [Матрица `model-parity-surfaces.json`](model-parity-surfaces.json)
- [Исключения](model-parity-exceptions.md) · [Входная матрица](model-parity-1.2.json)
- [Пример заполнения A3954](model-parity-fill-a3954.md)
- [Baseline дедупликации](dedup-baseline.md)
