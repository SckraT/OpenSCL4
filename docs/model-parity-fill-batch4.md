# Заполнение паритета batch 4: шесть моделей четырёх семейств

**Фаза:** 0.2 плана дедупликации ([#312](https://github.com/SckraT/OpenSCL4/issues/312), план §2).
**База:** `origin/master` `78f3ed8517f7a85fffac60968ffc5aabf19e97ec` (merge batch 3, PR #367).
**Ветка:** `codex/parity-fill-batch4`, worktree `D:\OpenSCL4-wt\parity-fill-batch4`,
`CARGO_TARGET_DIR=D:\OpenSCL4-target\parity-fill-batch4`.
**Дата прогона:** 2026-12-12.

Этот документ — четвёртый пример заполнения модели/семейства в
[`model-parity-surfaces.json`](model-parity-surfaces.json) по правилам
[гейта паритета](dedup-parity-gate.md), после [примера A3954](model-parity-fill-a3954.md),
[примера batch 2](model-parity-fill-batch2.md) и [примера batch 3](model-parity-fill-batch3.md).
Взяты шесть моделей четырёх семейств: paired A3388 (dualWithPeers), single-with-peers A3040,
dual-state A3948 и A3945, DRC separate-identity A3931 и A3935. У каждой 18–22 клетки `unknown`
на модульных поверхностях; большая часть подтверждается существующими `test:`-доказательствами
пилота и CLI, а семейные различия (paired/dual-состояние, DRC-кривая, отключённые кнопки
в захвате, packed manual-уровни) определяют, какие клетки остаются `unknown`.

## 1. Задача и границы

Заполнить клетки `desktop-pilot` и `cli` шести моделей, для которых есть (или добавляется
test-only) доказательство доступности возможности. Не трогать `missing`/`exception`, не
добавлять исключений без owner-approved id, не менять правила гейта, продуктовый код и строки
других моделей. `release-desktop` в этой работе не менялся.

| Модель  | Семейство          | Возможностей | Заполнено | Осталось `unknown` | `missing` |
| ------- | ------------------ | -----------: | --------: | -----------------: | --------: |
| `A3388` | `dualWithPeers`    |           24 |        31 |                  5 |         2 |
| `A3948` | `dualState`        |           23 |        29 |                  7 |         2 |
| `A3040` | `singleWithPeers`  |           29 |        33 |                  6 |         8 |
| `A3931` | `separateIdentity` |           27 |        23 |                 19 |         2 |
| `A3935` | `separateIdentity` |           27 |        23 |                 19 |         2 |
| `A3945` | `dualState`        |           26 |        35 |                  7 |         2 |

Итого **174 клетки** (82 `desktop-pilot` + 92 `cli`) и 81 оставшаяся клетка на этих моделях
(63 `unknown` + 18 `missing`). Выше «возможностей» — строки `demoSettings`; «заполнено» может
быть больше, потому что модель имеет больше клеток, чем строк: `presetEqualizerProfile` и
`missing`-строки не входят в заполнение, а `release-desktop` не менялся.

## 2. Методика

1. Список пробелов: `python scripts/model_parity_surfaces.py --report --json`, фильтр по шести
   кодам и статусам `unknown`/`missing`. До работы: 36 `unknown` у A3388 и A3948, 39 у A3040,
   42 у A3931, A3935 и A3945 (плюс 18 `missing`).
2. **CLI** (`cli/tests/device.rs`, поверхность `openscl4 device`). Добавлены четыре test-only
   characterization-теста, каждый из которых называет модель, её собственные значения
   виртуального responder'а и точный набор каталога:
    - `the_dual_with_peers_family_reads_and_controls_its_confirmed_state` — A3388: обе батареи,
      кейс, прошивки, `twsStatus`; запись и подтверждение кривой, `buttonsEnabled`, четырёх
      press-действий, multipoint и low-battery prompt; сохранение и применение профиля
      `+Parity`; acknowledged reset;
    - `the_dual_state_batch_four_families_read_their_confirmed_state` — A3948 (одна кривая,
      шесть кнопок, touch tone) и A3945 (кейс, gaming mode, wearing detection); кнопки и
      touch tone у A3948/A3945 подтверждаются каталогом и подтверждённым чтением, потому что
      виртуальные responder'ы не применяют эти записи; gaming/wearing detection A3945 и кривые
      обеих моделей — подтверждённые записи; профиль и reset;
    - `the_drc_separate_identity_families_confirm_their_ambient_controls` — A3931/A3935: обе
      батареи, прошивки, `twsStatus`; запись и подтверждение ambient-режима, его NC/trancparency
      sub-mode'ов, touch tone, auto power off и кривой; профиль и reset;
    - `the_single_with_peers_family_confirms_its_mode_controls` — A3040: батарея и прошивка;
      ambient-режим, три флага mode cycle, double press, кривая, high-volume limiter (три
      настройки), multipoint, voice/low-battery prompts, LDAC и auto power off — все записи
      подтверждены свежим чтением; профиль и применение сохранённого профиля.
      В `add_demo` добавлены адреса A3388, A3948, A3040, A3931, A3935 и A3945, поэтому тесты
      открывают собственный виртуальный responder модели, а не общий fixture.
3. **`desktop-pilot`** (`desktop/src/pilot/*`). Добавлены три test-only теста в модулях пилота,
   повторяющие существующие паттерны batch 2/3:
    - `app_wiring` — батарейные плитки Overview и пара прошивок About для всех шести моделей:
      состояния берутся из виртуальной сессии, публикуются в headless-окно тем же
      `publish_for_test` и сверяются с точными значениями responder'а; у A3388 и A3945 третья
      плитка — подтверждённый заряд кейса, у A3040 единственная плитка — батарея наушников;
    - `app_eq` — подтверждённая кривая и пользовательская правка для всех шести моделей
      (`EqState::available`, `read_only`, `custom_equalizer_curve_writable`, совпадение
      показанных band-значений); A3040 показывает свои 8 видимых band'ов из 10 stored;
    - `app_settings` — те же каталог-в-страницы правила, из которых строятся страницы пилота:
      Controls (paired/family-кнопки, mode cycle, double press, touch tone, reset), Connections
      (multipoint), Power (auto power off, voice/low-battery prompts), Sound and effects (LDAC,
      gaming mode), Comfort (wearing detection, high-volume limiter) и Case (заряд кейса).
      `ambientSoundMode` A3931/A3935 на пилоте уже был подтверждён существующим семейным тестом
      `app_modes::the_shared_ambient_models_offer_and_confirm_both_sub_modes`, который прогоняет
      страницу на VirtualA3931/VirtualA3935; отдельного теста не добавлялось.
4. Честность: на модульных поверхностях записан только `test:` (существующий или новый
   test-only); `source:` не использовался как замена проверке. Доказательства не переносились
   между моделями: каждый тест называет модель и её собственные значения. Гейт проверяет
   доступность, а не протокол (см. §4 гейта), поэтому там, где виртуальный responder не
   применяет запись (кнопки и touch tone A3948/A3945, кнопки A3931/A3935 в каталоге
   отсутствуют вовсе), тест подтверждает каталог и подтверждённое чтение, а не выдуманный
   write; корректность записи остаётся на `coreCoverage` и сессионных тестах. Продукт не
   менялся.
5. Записи `missing`/`exception` и 81 клетка без доказательства не менялись: неопределённость по
   правилам гейта остаётся `unknown`, а не превращается в исключение.

## 3. Что заполнено

### 3.1 `cli` (92 клетки)

| Возможности                                                                                    | Модели                            | Доказательство                                                                                                                                                                                                                                                                  |
| ---------------------------------------------------------------------------------------------- | --------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `batteryLevelLeft`, `batteryLevelRight`, `firmwareVersionLeft`, `firmwareVersionRight`         | A3388, A3948, A3931, A3935, A3945 | `test:cli/tests/device.rs::the_dual_with_peers_family_reads_and_controls_its_confirmed_state` / `…::the_dual_state_batch_four_families_read_their_confirmed_state` / `…::the_drc_separate_identity_families_confirm_their_ambient_controls` (точные `90%`/`100%`/`0%` и версии) |
| `caseBatteryLevel`                                                                             | A3388, A3945                      | те же paired/dual-state тесты (точные `80%`/`0%`)                                                                                                                                                                                                                               |
| `twsStatus`                                                                                    | A3388, A3948, A3945, A3931, A3935 | те же три теста (подтверждённое `Connected`)                                                                                                                                                                                                                                    |
| `batteryLevel`, `firmwareVersion`                                                              | A3040                             | `test:cli/tests/device.rs::the_single_with_peers_family_confirms_its_mode_controls` (`60%`, `02.34`)                                                                                                                                                                            |
| `ambientSoundMode`                                                                             | A3040, A3931, A3935               | `…::the_single_with_peers_family_confirms_its_mode_controls` / `…::the_drc_separate_identity_families_confirm_their_ambient_controls` (`Transparency` подтверждён свежим чтением)                                                                                               |
| `noiseCancelingMode`, `transparencyMode`                                                       | A3931, A3935                      | `test:cli/tests/device.rs::the_drc_separate_identity_families_confirm_their_ambient_controls` (`Indoor`/`FullyTransparent` подтверждены)                                                                                                                                        |
| `customEqualizerProfile`                                                                       | все шесть                         | семейные тесты (кривая сохранена как профиль `Parity`, профиль появился в каталоге и применён)                                                                                                                                                                                  |
| `volumeAdjustments`                                                                            | все шесть                         | семейные тесты (8-полосная кривая записана и прочитана обратно; у A3948/A3945 кривая — подтверждённая запись, у остальных тоже)                                                                                                                                                 |
| `buttonsEnabled`, `leftDoublePress`, `rightDoublePress`, `leftTriplePress`, `rightTriplePress` | A3388                             | `…::the_dual_with_peers_family_reads_and_controls_its_confirmed_state` (все четыре действия и флаг записаны и подтверждены)                                                                                                                                                     |
| `leftSinglePress` … `rightLongPress` (шесть кнопок)                                            | A3948, A3945                      | `…::the_dual_state_batch_four_families_read_their_confirmed_state` (каталог и подтверждённое чтение; у A3948 четыре действия назначены, у A3945 — ни одного)                                                                                                                    |
| `touchTone`                                                                                    | A3931, A3935                      | `…::the_drc_separate_identity_families_confirm_their_ambient_controls` (запись `true` подтверждена)                                                                                                                                                                             |
| `touchTone`                                                                                    | A3948, A3945                      | `…::the_dual_state_batch_four_families_read_their_confirmed_state` (каталог и подтверждённое чтение; responder не применяет запись)                                                                                                                                             |
| `dualConnections`, `lowBatteryPrompt`                                                          | A3388, A3040                      | paired- и single-with-peers-тесты (запись подтверждена)                                                                                                                                                                                                                         |
| `autoPowerOff`                                                                                 | A3040, A3931, A3935               | single-with-peers- и DRC-тесты (запись подтверждена)                                                                                                                                                                                                                            |
| `doublePress`, `normalModeInCycle`, `transparencyModeInCycle`, `noiseCancelingModeInCycle`     | A3040                             | `…::the_single_with_peers_family_confirms_its_mode_controls`                                                                                                                                                                                                                    |
| `limitHighVolume`, `limitHighVolumeDbLimit`, `limitHighVolumeRefreshRate`                      | A3040                             | тот же тест (`true`/`85`/`10s` подтверждены)                                                                                                                                                                                                                                    |
| `voicePrompt`, `ldac`                                                                          | A3040                             | тот же тест (запись подтверждена)                                                                                                                                                                                                                                               |
| `gamingMode`, `wearingDetection`                                                               | A3945                             | `…::the_dual_state_batch_four_families_read_their_confirmed_state` (запись `true` подтверждена)                                                                                                                                                                                 |
| `resetButtonsToDefault`                                                                        | A3388, A3948, A3945, A3931, A3935 | семейные тесты (действие принято как acknowledged)                                                                                                                                                                                                                              |

### 3.2 `desktop-pilot` (82 клетки)

| Возможности                                                                                                | Модели                               | Доказательство                                                                                                                                                                                     |
| ---------------------------------------------------------------------------------------------------------- | ------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `batteryLevelLeft`, `batteryLevelRight`, `caseBatteryLevel`, `firmwareVersionLeft`, `firmwareVersionRight` | все шесть (кроме single-полей A3040) | `test:desktop/src/pilot/app_wiring.rs::the_batch_four_families_publish_their_confirmed_batteries_and_firmware` (плитки Overview с точными значениями, кейс — третья плитка, и пара прошивок About) |
| `batteryLevel`, `firmwareVersion`                                                                          | A3040                                | тот же тест (единственная плитка батареи наушников и прошивка `02.34`)                                                                                                                             |
| `customEqualizerProfile`, `volumeAdjustments`                                                              | все шесть                            | `test:desktop/src/pilot/app_eq.rs::the_batch_four_families_show_and_can_edit_their_confirmed_curve` (подтверждённая кривая и пользовательская правка)                                              |
| `buttonsEnabled`, `leftDoublePress`, `rightDoublePress`, `leftTriplePress`, `rightTriplePress`             | A3388                                | `test:desktop/src/pilot/app_settings.rs::the_batch_four_families_publish_their_confirmed_settings_pages` (строки Controls из общего каталога)                                                      |
| `leftSinglePress` … `rightLongPress` (шесть кнопок)                                                        | A3948, A3945                         | тот же тест (строки Controls)                                                                                                                                                                      |
| `touchTone`                                                                                                | A3948, A3945, A3931, A3935           | тот же тест (строка Controls)                                                                                                                                                                      |
| `resetButtonsToDefault`                                                                                    | A3388, A3948, A3945, A3931, A3935    | тот же тест (действие на странице Controls)                                                                                                                                                        |
| `dualConnections`                                                                                          | A3388, A3040                         | тот же тест (страница Connections)                                                                                                                                                                 |
| `lowBatteryPrompt`, `voicePrompt`, `autoPowerOff`                                                          | A3388 / A3040 / A3040, A3931, A3935  | тот же тест (страница Power)                                                                                                                                                                       |
| `doublePress`, `normalModeInCycle`, `transparencyModeInCycle`, `noiseCancelingModeInCycle`                 | A3040                                | тот же тест (строки Controls и cycle-панель)                                                                                                                                                       |
| `limitHighVolume`, `limitHighVolumeDbLimit`, `limitHighVolumeRefreshRate`                                  | A3040                                | тот же тест (страница Comfort, панель high-volume limiter)                                                                                                                                         |
| `ldac`, `gamingMode`                                                                                       | A3040 / A3945                        | тот же тест (страница Sound and effects)                                                                                                                                                           |
| `wearingDetection`                                                                                         | A3945                                | тот же тест (страница Comfort)                                                                                                                                                                     |
| `caseBatteryLevel`                                                                                         | A3388, A3945                         | тот же тест (страница Case) + `app_wiring` (плитка кейса)                                                                                                                                          |
| `ambientSoundMode`                                                                                         | A3931, A3935                         | `test:desktop/src/pilot/app_modes.rs::the_shared_ambient_models_offer_and_confirm_both_sub_modes` (семейный тест страницы, уже существовавший)                                                     |

Новые тесты — только доказательство существующего поведения (characterization): продукт не
менялся, гейт не ослаблялся, все тесты зелёные на текущем коде.

## 4. Что осталось и почему

На шести моделях осталось **81 клетка**: 63 `unknown` и 18 `missing`.

| Строки                                                           | Поверхности                                          | Клеток | Причина                                                                                                                                                                                                                                                                                       |
| ---------------------------------------------------------------- | ---------------------------------------------------- | -----: | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `hostDevice`                                                     | A3388, A3948, A3945, A3931, A3935, обе модульные     |     10 | Shared-декодеры A3388/A3948/A3945/A3931/A3935 не публикуют `host_device` в `DeviceState` (paired-модели держат host в `paired.tws.host`, а CLI-каталог и пилот читают `state.host_device`), поэтому ни каталог, ни окно строку не показывают. Нужна продуктовая работа или решение владельца. |
| `isChargingLeft`, `isChargingRight`                              | A3948, A3945, A3931, A3935                           |     16 | Ни один из четырёх декодеров не заполняет `battery_charging` (у всех `None` в `decode_state`). Каталог не может показать флаг, которого нет в состоянии; окно его тоже не рисует. Нужна продуктовая работа (декодировать поле) или исключение владельца.                                      |
| `leftSinglePress` … `rightLongPress` (шесть кнопок)              | A3931, A3935 на обеих                                |     24 | Захваченное reference-состояние A3931/A3935 сообщает все кнопки отключёнными, а общий каталог по legacy-правилу скрывает disabled-кнопку; на пилоте строк Controls тоже нет. Нужен захват с включёнными кнопками или решение владельца, что disabled-правило достаточно.                      |
| `touchTone`                                                      | A3388, обе модульные                                 |      2 | Декодер paired-состояния кладёт флаг в `paired.touch_tone`, а каталог читает `state.touch_tone`, поэтому строка не появляется ни в CLI, ни в пилоте. Нужна продуктовая работа (публиковать флаг) или решение владельца.                                                                       |
| `singlePress`                                                    | A3040, обе модульные                                 |      2 | В модульном каталоге нет setting id `singlePress`: A3040 регистрирует только `doublePress`, а legacy `SinglePress` не имеет каталог-правила. Нужна продуктовая работа или решение владельца.                                                                                                  |
| `manualNoiseCanceling`, `manualTransparency`                     | A3040, обе модульные                                 |      4 | Packed manual-уровни A3040 декодируются в `SoundModeControls::A3040`, но каталог не выставляет их как настройки (нет правила `SettingId::ManualNoiseCanceling`/`ManualTransparency` для этого layout). Нужна продуктовая работа или решение владельца.                                        |
| `twsStatus`                                                      | A3388, A3948, A3945, A3931, A3935 на `desktop-pilot` |      5 | Пилот не рисует information-строку TWS: флаг используется только для бейджа «1 earbud» и правила missing-earbud (то же решение, что у A3954 и batch 3). Нужна строка в окне или решение владельца.                                                                                            |
| `presetEqualizerProfile`                                         | все шесть, обе поверхности                           |     12 | Остаётся `missing`: причина уже записана — «No core table exists for `presetEqualizerProfile`». Не менялась.                                                                                                                                                                                  |
| `transparencyMode`, `noiseCancelingMode`, `windNoiseSuppression` | A3040, обе поверхности                               |      6 | Остаётся `missing`: причина уже записана — «not decoded as user settings». Не менялась.                                                                                                                                                                                                       |

Именно 63 `unknown` складываются как 10 `hostDevice` + 16 `isCharging*` + 24 кнопки
A3931/A3935 + 2 `touchTone` A3388 + 2 `singlePress` A3040 + 4 manual-уровня A3040 + 5
`twsStatus` на пилоте; 18 `missing` — 12 `presetEqualizerProfile` + 6 A3040 sub-полей.
На момент этого batch эти клетки **не** превращены в `exception`: owner-approved id для них
тогда не было, а неопределённость по правилам гейта — `unknown`, не исключение. Позже, решением
владельца #372 (2026-12-13), 24 кнопки A3931/A3935 записаны как `EXC-008`: клетки остаются
исключением до захвата с включёнными кнопками.

## 5. Готовность гейта до и после

| Метрика                             | До (база `78f3ed851`) |            После batch 4 |         Δ |
| ----------------------------------- | --------------------: | -----------------------: | --------: |
| `verified`                          |                  1815 |                     1989 |      +174 |
| `exception`                         |                   126 |                      126 |         0 |
| `missing`                           |                   113 |                      113 |         0 |
| `unknown`                           |                  1349 |                     1175 |      −174 |
| Готовность (`verified`+`exception`) |  1941 / 3403 = 57,0 % | 2115 / 3403 = **62,2 %** | +5,2 п.п. |

По поверхностям:

| Поверхность     | До (verified / unknown) | После (verified / unknown) |
| --------------- | ----------------------: | -------------------------: |
| `desktop-pilot` |               337 / 675 |                  419 / 593 |
| `cli`           |               344 / 674 |                  436 / 582 |

`--check` остаётся **красным**: 1288 блокирующих строк вместо 1462. Это ожидаемо — гейт
закрывают parity-работа R1–R8/Ф0 по всем 40 моделям, а не один PR по шести моделям.

## 6. Проверки

```sh
python -m unittest discover -s scripts/tests -v
python scripts/model_parity_surfaces.py --report
python scripts/model_parity_surfaces.py --check   # намеренно красный: 1288 строк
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
| `python scripts/model_parity_surfaces.py --report`                                                          | 1989 `verified`, 126 `exception`, 113 `missing`, 1175 `unknown`; готовность 62,2 %                                                          |
| `python scripts/model_parity_surfaces.py --check`                                                           | exit 1 — 1288 блокирующих строк, это ожидаемо                                                                                               |
| `prettier --check docs/*.md`                                                                                | новый документ и правки гейта/baseline чисты на LF-копиях; `dedup-parity-gate.md` падает на том же pre-existing JSON-примере, что и на базе |
| `cargo fmt --all --check`                                                                                   | OK                                                                                                                                          |
| `cargo test --locked -p openscq30-cli --test device`                                                        | 48 passed, 0 failed                                                                                                                         |
| `cargo test --locked -p openscq30-lib -p openscq30-desktop`                                                 | 874 passed, 0 failed, 2 ignored (lib 414 + desktop 460)                                                                                     |
| `cargo clippy --locked -p openscq30-lib -p openscq30-desktop -p openscq30-cli --all-targets -- -D warnings` | OK, предупреждений нет                                                                                                                      |
| `cargo build --locked -p openscq30-desktop --bin openscl4`                                                  | OK                                                                                                                                          |

Новые тесты зелёные на текущем коде: это characterization-тесты существующего поведения, продукт
не менялся. По CRLF: рабочее дерево Windows использует `core.autocrlf=true`, поэтому локальный
`prettier --check docs/*.md` ругается на переводы строк; проверка на LF-копиях, как в baseline,
показывает те же pre-existing файлы, что и на базе, — этим PR форматирование не ухудшено.

## 7. Что требует продукта или владельца

- `hostDevice` — публиковать host device в `DeviceState` у A3388/A3948/A3945/A3931/A3935
  (сейчас его видит только `paired.tws.host`) и показать information-строку в пилоте, либо
  owner-approved исключение для 10 клеток.
- `isChargingLeft`/`isChargingRight` — декодировать флаг зарядки у A3948/A3945/A3931/A3935 и
  показать его в каталоге/пилоте, либо owner-approved исключение для 16 клеток.
- Кнопки A3931/A3935 — захват состояния с включёнными кнопками (сейчас reference сообщает все
  кнопки disabled, и legacy-правило каталога их скрывает), либо решение владельца, что
  disabled-правило достаточно для 24 клеток.
- `touchTone` A3388 — публиковать пару-флаг в `state.touch_tone` (сейчас он только в
  `paired.touch_tone`), либо решение владельца.
- `singlePress` A3040 — setting id и каталог-правило для одиночного нажатия, либо решение
  владельца.
- `manualNoiseCanceling`/`manualTransparency` A3040 — выставить packed manual-уровни как
  настройки каталога, либо решение владельца.
- `twsStatus` на `desktop-pilot` — information-строка TWS в окне пилота (сейчас флаг живёт
  только в бейдже «1 earbud») или решение владельца, что бейджа достаточно.
- `presetEqualizerProfile` и A3040 sub-поля — прежние `missing`: core-таблица пресетов и
  декодирование sub-полей как пользовательских настроек (как и было в отчёте гейта).

## 8. Ссылки

- [Гейт паритета](dedup-parity-gate.md) · [Матрица `model-parity-surfaces.json`](model-parity-surfaces.json)
- [Исключения](model-parity-exceptions.md) · [Входная матрица](model-parity-1.2.json)
- [Пример заполнения A3954](model-parity-fill-a3954.md)
- [Пример заполнения batch 2](model-parity-fill-batch2.md)
- [Пример заполнения batch 3](model-parity-fill-batch3.md)
- [Baseline дедупликации](dedup-baseline.md)
