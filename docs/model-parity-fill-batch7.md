# Заполнение паритета batch 7: шесть моделей двух семейств

**Фаза:** 0.2 плана дедупликации ([#312](https://github.com/SckraT/OpenSCL4/issues/312), план §2).
**База:** `origin/master` `d63e75b672bcd4d32e715f315bdaaf8635034ba3` (merge batch 6, PR #370).
**Ветка:** `codex/parity-fill-batch7`, worktree `D:\OpenSCL4-wt\parity-fill-batch7`,
`CARGO_TARGET_DIR=D:\OpenSCL4-target\parity-fill-batch7`.
**Дата прогона:** 2026-12-12.

Этот документ — седьмой пример заполнения модели/семейства в
[`model-parity-surfaces.json`](model-parity-surfaces.json) по правилам
[гейта паритета](dedup-parity-gate.md), после [примера A3954](model-parity-fill-a3954.md) и
[примеров batch 2](model-parity-fill-batch2.md)–[batch 6](model-parity-fill-batch6.md). Взяты
шесть моделей двух семейств: dual-state A3952 (Liberty 3 Pro) и A3947 (Liberty 4 NC),
dual-with-peers A3955 (P40i), A3957 (Liberty 5) и D1202/D1202C (P31i и R60i NC). У D1202 и
D1202C общий драйвер, формат кадров и каталог: оба кода сообщают модельный номер `1202` в
серийном номере, поэтому публичный код выбирается по записанному RFCOMM service UUID
(`...e7d1202` для P31i и `...e71202c` для R60i NC), а демо-пара каждого кода открывается со своим
service id. Семейные различия (шестибайтовый расширенный блок A3952/A3947, семибайтные режимы
A3955/A3957, приватный D1202-блок и плиточная страница Sound modes пилота) определяют, какие
клетки остаются `unknown`.

## 1. Задача и границы

Заполнить клетки `desktop-pilot` и `cli` шести моделей, для которых есть (или добавляется
test-only) доказательство доступности возможности. Не трогать `missing`/`exception`, не
добавлять исключений без owner-approved id, не менять правила гейта, продуктовый код и строки
других моделей. `release-desktop` в этой работе не менялся.

| Модель   | Семейство       | Возможностей | Заполнено | Осталось `unknown` | `missing` |
| -------- | --------------- | -----------: | --------: | -----------------: | --------: |
| `A3952`  | `dualState`     |           37 |        51 |                 12 |         2 |
| `A3947`  | `dualState`     |           45 |        63 |                 12 |         6 |
| `A3955`  | `dualWithPeers` |           46 |        61 |                 12 |         5 |
| `A3957`  | `dualWithPeers` |           48 |        70 |                 13 |         2 |
| `D1202`  | `dualWithPeers` |           45 |        53 |                 14 |        10 |
| `D1202C` | `dualWithPeers` |           45 |        53 |                 14 |        10 |

Итого **351 клетка** (156 `desktop-pilot` + 195 `cli`) и 112 оставшихся клеток на этих моделях
(77 `unknown` + 35 `missing`). Выше «возможностей» — строки `demoSettings`; «заполнено» может
быть больше, потому что у каждой возможности две модульные поверхности, а `release-desktop` не
менялся.

## 2. Методика

1. Список пробелов: `python scripts/model_parity_surfaces.py --report --json`, фильтр по шести
   кодам и статусам `unknown`/`missing`. До работы: 463 клетки — 428 `unknown` (63 у A3952, 75 у
   A3947, 73 у A3955, 83 у A3957, по 67 у D1202 и D1202C) и 35 `missing`.
2. **CLI** (`cli/tests/device.rs`, поверхность `openscl4 device`). Добавлены пять test-only
   characterization-тестов; каждый называет модель, её собственные значения виртуального
   responder'а и точный набор каталога:
    - `the_dual_state_liberty_three_pro_batch_seven_controls_its_confirmed_state` — A3952: обе
      батареи, кейс, пара прошивок, `twsStatus`, ambient-режим и его adaptive/manual NC и
      transparency суб-режимы, wind suppression, `adaptiveNoiseCanceling` (чтение), три cycle-флага
      (только чтение — responder не применяет их запись), шесть кнопок, `ldac`, `touchTone`,
      `wearingDetection`/`wearingTone`, `autoPowerOff`, подтверждённая запись перечисленных строк,
      чтение кривой, сохранение профиля `Parity`, acknowledged reset;
    - `the_liberty_four_nc_batch_seven_controls_its_confirmed_state` — A3947: обе батареи, кейс,
      прошивки, `twsStatus`, ambient-режим, NC/transparency/transportation/manual/wind/
      environmentDetection, `windNoiseDetected` (чтение), `adaptiveNoiseCanceling` (чтение), limit
      high volume, gaming/leak/surround/lock/tone/prompt-строки, восемь press-действий (только
      чтение — responder не применяет их запись), кривая и применение профиля `Parity`, reset;
    - `the_p40i_batch_seven_reads_and_controls_its_confirmed_state` — A3955: обе батареи, кейс,
      прошивки, `twsStatus`, ambient-режим, NC/transparency/manual/multiScene/wind/
      `ancPersonalizedToEarCanal`, `windNoiseDetected` и `adaptiveNoiseCanceling` (чтения), три
      cycle-флага, восемь press-действий (только чтение), limit high volume, multipoint,
      `touchTone`/`lowBatteryPrompt`, `autoPowerOff`, кривая и профиль, reset;
    - `the_liberty_five_batch_seven_controls_its_confirmed_state` — A3957: обе батареи, кейс,
      прошивки, `twsStatus`, ambient-режим, NC/transparency/manual/transportation/wind,
      `windNoiseDetected` (чтение), три cycle-флага, восемь press-действий (запись подтверждена),
      limit high volume, multipoint, `ldac`, wear/tone/leak/gaming, `touchTone`/`lowBatteryPrompt`,
      `autoPowerOff`, кривая и профиль, reset;
    - `check_d1202_family` + `the_d1202_family_batch_seven_controls_its_confirmed_state` — D1202 и
      D1202C: обе батареи, кейс, прошивки, `twsStatus`, `hostDevice`, ambient-режим, восем
      press-действий, limit high volume, multipoint, `ldac`, `spatialAudio`, `touchTone`/
      `lowBatteryPrompt`, `autoPowerOff`, кривая и профиль, reset. Оба кода проверяются своими
      значениями (прошивки `01.83`/`04.89`, кейс `40%`/`100%`, limit `90`/`95`, разные кривые и
      жесты), поэтому тест подтверждает и различие публичных кодов.
      В `add_demo` добавлены адреса A3952, A3947, A3957, D1202 и D1202C; A3955 уже имел свой,
      поэтому каждый тест открывает собственный виртуальный responder модели. Демо-пара
      D1202/D1202C передаёт в сессию service UUID модели (`SavedDevice::target` →
      `registry::service_id`), то есть CLI-поверхность проходит тот же путь выбора публичного
      кода, что и физическое подключение.
3. **`desktop-pilot`** (`desktop/src/pilot/*`). Добавлены три test-only теста, повторяющие
   паттерны batch 2–6:
    - `app_wiring` — батарейные плитки Overview и прошивки About для всех шести моделей:
      состояния берутся из виртуальной сессии, публикуются в headless-окно тем же
      `publish_for_test` и сверяются с точными значениями responder'а; у D1202/D1202C сессия
      открывается с их service UUID;
    - `app_eq` — подтверждённая кривая и пользовательская правка для всех шести моделей
      (`EqState::available`, `read_only`, `custom_equalizer_curve_writable`, совпадение показанных
      band-значений);
    - `app_settings` — те же каталог-в-страницы правила, из которых строятся страницы пилота:
      Controls (шесть кнопок A3952, восемь у A3947/A3955/A3957 и D1202/D1202C, cycle-флаги,
      `touchTone`, `touchLock` A3947, `resetButtonsToDefault`), Connections
      (`dualConnections`), Power (`lowBatteryPrompt`, `autoPowerOff`), Comfort
      (limiter, `wearingDetection`/`wearingTone`, sound leak), Sound and effects (`ldac`,
      `gamingMode`, `surroundSound`, `spatialAudio`) и Case (заряд кейса). `ambientSoundMode`
      всех шести на пилоте уже подтверждён существующими `app_modes`-тестами
      (`the_dual_six_byte_family_gets_tiles_and_its_typed_ambient_write` для A3952 и
      `every_remaining_ambient_contract_has_one_fixture_on_the_page` для остальных), поэтому
      отдельного теста не добавлялось.
4. Честность: на модульных поверхностях записан только `test:` (новый test-only); `source:` не
   использовался как замена проверке. Доказательства не переносились между моделями: каждый тест
   называет модель и её собственные значения. Гейт проверяет доступность, а не протокол (см. §4
   гейта), поэтому там, где виртуальный responder не применяет запись (cycle-флаги A3952,
   восемь кнопок A3947 и A3955, кривая A3952), тест подтверждает каталог и подтверждённое
   чтение, а не выдуманный write; корректность записи остаётся на `coreCoverage` и сессионных
   тестах. Продукт не менялся.
5. Записи `missing`/`exception` и 112 клеток без доказательства не менялись: неопределённость по
   правилам гейта остаётся `unknown`, а не превращается в исключение.

## 3. Что заполнено

### 3.1 `cli` (195 клеток)

| Возможности                                                                                                                                                                                                                    | Модели                                    | Доказательство                                                                                                                                                                      |
| ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ----------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `batteryLevelLeft`, `batteryLevelRight`, `caseBatteryLevel`, `firmwareVersionLeft`, `firmwareVersionRight`, `twsStatus`                                                                                                        | A3952, A3947, A3955, A3957                | модельные тесты (точные `80%`/`80%`/`80%`, `40%`/`80%`/`40%`, `100%`/`100%`/`60%`, `90%`/`90%`/`30%`, пары прошивок `04.96`, `05.88`, `01.61`, `03.90`, подтверждённый `Connected`) |
| те же строки + `hostDevice`                                                                                                                                                                                                    | D1202, D1202C                             | `test:cli/tests/device.rs::the_d1202_family_batch_seven_controls_its_confirmed_state` (`100%`/`100%`/`40%` у P31i и `100%`/`100%`/`100%` у R60i NC, `01.83`/`04.89`, `Right`)       |
| `adaptiveNoiseCanceling` (чтение), `ambientSoundMode`, `transparencyMode`, `noiseCancelingMode`, `manualNoiseCanceling`, `windNoiseSuppression`                                                                                | A3952                                     | `…::the_dual_state_liberty_three_pro_batch_seven_controls_its_confirmed_state` (режимы и ветер записаны и подтверждены свежим чтением; adaptive-значение только читается)           |
| `adaptiveNoiseCanceling` (чтение), `ambientSoundMode`, `transparencyMode`, `noiseCancelingMode`, `manualNoiseCanceling`, `windNoiseSuppression`, `environmentDetection`, `transportationMode`, `windNoiseDetected` (чтение)    | A3947                                     | `…::the_liberty_four_nc_batch_seven_controls_its_confirmed_state` (все перечисленные строки, кроме двух чтений, записаны и подтверждены)                                            |
| `ambientSoundMode`, `transparencyMode`, `noiseCancelingMode`, `manualNoiseCanceling`, `multiSceneNoiseCanceling`, `ancPersonalizedToEarCanal`, `windNoiseSuppression`, `windNoiseDetected` и `adaptiveNoiseCanceling` (чтения) | A3955                                     | `…::the_p40i_batch_seven_reads_and_controls_its_confirmed_state` (записи подтверждены свежим чтением)                                                                               |
| `ambientSoundMode`, `transparencyMode`, `noiseCancelingMode`, `manualNoiseCanceling`, `transportationMode`, `windNoiseSuppression`, `windNoiseDetected` (чтение)                                                               | A3957                                     | `…::the_liberty_five_batch_seven_controls_its_confirmed_state` (записи подтверждены свежим чтением)                                                                                 |
| `normalModeInCycle`, `transparencyModeInCycle`, `noiseCancelingModeInCycle`                                                                                                                                                    | A3952, A3955, A3957                       | семейные тесты (у A3952 — подтверждённое чтение, responder не применяет запись; у A3955/A3957 — подтверждённая запись)                                                              |
| `leftSinglePress` … `rightLongPress` (шесть кнопок)                                                                                                                                                                            | A3952                                     | `…::the_dual_state_liberty_three_pro_batch_seven_controls_its_confirmed_state` (записи подтверждены)                                                                                |
| `leftSinglePress` … `rightTriplePress` (восемь действий)                                                                                                                                                                       | A3947, A3955                              | соответствующие модельные тесты (восемь действий подтверждены чтением; responder не применяет запись)                                                                               |
| `leftSinglePress` … `rightTriplePress` (восемь действий)                                                                                                                                                                       | A3957, D1202, D1202C                      | соответствующие модельные тесты (восемь действий записаны и подтверждены)                                                                                                           |
| `limitHighVolume`, `limitHighVolumeDbLimit`, `limitHighVolumeRefreshRate`                                                                                                                                                      | A3947, A3955, A3957, D1202, D1202C        | модельные тесты (запись и свежее чтение; у A3947 refresh rate `1m`, у остальных `10s`)                                                                                              |
| `dualConnections`                                                                                                                                                                                                              | A3955, A3957, D1202, D1202C               | модельные тесты (запись подтверждена)                                                                                                                                               |
| `ldac`                                                                                                                                                                                                                         | A3952, A3957, D1202, D1202C               | модельные тесты (запись подтверждена)                                                                                                                                               |
| `lowBatteryPrompt`                                                                                                                                                                                                             | A3947, A3955, A3957, D1202, D1202C        | модельные тесты (запись подтверждена)                                                                                                                                               |
| `spatialAudio`                                                                                                                                                                                                                 | D1202, D1202C                             | `…::the_d1202_family_batch_seven_controls_its_confirmed_state` (включение подтверждено; `spatialAudioMode` остаётся `unknown` — сессия не выставляет команду режима)                |
| `touchTone`, `wearingDetection`, `wearingTone`, `gamingMode`, `soundLeakCompensation`, `surroundSound`, `touchLock`, `autoPowerOff`                                                                                            | по моделям                                | модельные тесты (запись подтверждена свежим чтением)                                                                                                                                |
| `resetButtonsToDefault`                                                                                                                                                                                                        | A3952, A3947, A3955, A3957, D1202, D1202C | модельные тесты (действие принято как acknowledged)                                                                                                                                 |
| `volumeAdjustments`, `customEqualizerProfile`                                                                                                                                                                                  | A3952                                     | `…::the_dual_state_liberty_three_pro_batch_seven_controls_its_confirmed_state` (кривая читается, профиль `Parity` сохраняется; запись кривой responder не эхо-подтверждает)         |
| `volumeAdjustments`, `customEqualizerProfile`                                                                                                                                                                                  | A3947, A3955, A3957, D1202, D1202C        | соответствующие модельные тесты (кривая записана и подтверждена, профиль `Parity` сохранён и применён)                                                                              |

### 3.2 `desktop-pilot` (156 клеток)

| Возможности                                                                                                                           | Модели                             | Доказательство                                                                                                                                                                                                                                                                         |
| ------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `batteryLevelLeft`, `batteryLevelRight`, `caseBatteryLevel`, `firmwareVersionLeft`, `firmwareVersionRight`                            | все шесть                          | `test:desktop/src/pilot/app_wiring.rs::the_batch_seven_families_publish_their_confirmed_batteries_and_firmware` (плитки Overview: `80/80/80` у A3952, `40/80/40` у A3947, `100/100/60` у A3955, `90/90/30` у A3957, `100/100/40` у D1202, `100/100/100` у D1202C; пара прошивок About) |
| `volumeAdjustments`, `customEqualizerProfile`                                                                                         | все шесть                          | `test:desktop/src/pilot/app_eq.rs::the_batch_seven_families_show_and_can_edit_their_confirmed_curve` (подтверждённая кривая и пользовательская правка)                                                                                                                                 |
| `resetButtonsToDefault`, `touchTone`, кнопки, cycle-флаги                                                                             | A3952                              | `test:desktop/src/pilot/app_settings.rs::the_batch_seven_families_publish_their_confirmed_settings_pages` (шесть кнопок, три cycle-флага и reset на странице Controls)                                                                                                                 |
| `resetButtonsToDefault`, `touchTone`, `touchLock`, восемь кнопок                                                                      | A3947                              | тот же тест (страница Controls)                                                                                                                                                                                                                                                        |
| `resetButtonsToDefault`, `touchTone`, восемь кнопок, cycle-флаги                                                                      | A3955, A3957                       | тот же тест (страница Controls)                                                                                                                                                                                                                                                        |
| `resetButtonsToDefault`, `touchTone`, восемь кнопок                                                                                   | D1202, D1202C                      | тот же тест (страница Controls)                                                                                                                                                                                                                                                        |
| `wearingDetection`, `wearingTone`                                                                                                     | A3952                              | тот же тест (страница Comfort)                                                                                                                                                                                                                                                         |
| `limitHighVolume`, `limitHighVolumeDbLimit`, `limitHighVolumeRefreshRate`, `wearingTone`, `soundLeakCompensation`                     | A3947                              | тот же тест (страницы Comfort)                                                                                                                                                                                                                                                         |
| `limitHighVolume`, `limitHighVolumeDbLimit`, `limitHighVolumeRefreshRate`                                                             | A3955, D1202, D1202C               | тот же тест (страница Comfort)                                                                                                                                                                                                                                                         |
| `limitHighVolume`, `limitHighVolumeDbLimit`, `limitHighVolumeRefreshRate`, `wearingDetection`, `wearingTone`, `soundLeakCompensation` | A3957                              | тот же тест (страница Comfort)                                                                                                                                                                                                                                                         |
| `dualConnections`                                                                                                                     | A3955, A3957, D1202, D1202C        | тот же тест (страница Connections)                                                                                                                                                                                                                                                     |
| `lowBatteryPrompt`, `autoPowerOff`                                                                                                    | A3947, A3955, A3957, D1202, D1202C | тот же тест (страница Power)                                                                                                                                                                                                                                                           |
| `autoPowerOff`                                                                                                                        | A3952                              | тот же тест (страница Power)                                                                                                                                                                                                                                                           |
| `ldac`                                                                                                                                | A3952, A3957, D1202, D1202C        | тот же тест (страница Sound and effects)                                                                                                                                                                                                                                               |
| `gamingMode`, `surroundSound`                                                                                                         | A3947                              | тот же тест (страница Sound and effects)                                                                                                                                                                                                                                               |
| `gamingMode`, `ldac`                                                                                                                  | A3957                              | тот же тест (страница Sound and effects)                                                                                                                                                                                                                                               |
| `spatialAudio`                                                                                                                        | D1202, D1202C                      | тот же тест (страница Sound and effects)                                                                                                                                                                                                                                               |
| `caseBatteryLevel`                                                                                                                    | все шесть                          | тот же тест (страница Case) + `app_wiring` (плитка кейса)                                                                                                                                                                                                                              |

Новые тесты — только доказательство существующего поведения (characterization): продукт не
менялся, гейт не ослаблялся, все тесты зелёные на текущем коде.

## 4. Что осталось и почему

На шести моделях осталось **112 клеток**: 77 `unknown` и 35 `missing`.

| Строки                                                                                                                                                        | Поверхности                                                            | Клеток | Причина                                                                                                                                                                                      |
| ------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------- | -----: | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `isChargingLeft`, `isChargingRight`                                                                                                                           | все шесть, обе модульные                                               |     24 | Состояние этих моделей не декодирует флаг зарядки в каталог: строк зарядки нет ни в CLI, ни в пилоте. Нужна продуктовая работа или owner-approved исключение.                                |
| `hostDevice`                                                                                                                                                  | A3952/A3947/A3955/A3957 на обеих (8) + D1202/D1202C на пилоте (2)      |     10 | У первых четырёх каталог не выставляет host как настройку; пилот не рисует information-строку ни у одной модели. У D1202-семейства CLI `hostDevice` читает — эта клетка заполнена.           |
| `twsStatus`                                                                                                                                                   | все шесть на `desktop-pilot`                                           |      6 | Пилот не рисует information-строку TWS: флаг используется только для бейджа «1 earbud» и правила missing-earbud (то же решение, что у batch 3–6).                                            |
| `adaptiveNoiseCanceling`                                                                                                                                      | A3952/A3947/A3955/D1202/D1202C на пилоте (5) + D1202/D1202C на CLI (2) |      7 | Страница Sound modes пилота рисует плитки и суб-режимы только общего четырёхбайтового блока; у этих семейств `ModesState::rows()` пуст. У D1202-семейства каталог не выставляет строку.      |
| `manualNoiseCanceling`                                                                                                                                        | все шесть на пилоте (6) + D1202/D1202C на CLI (2)                      |      8 | То же ограничение страницы Sound modes; у D1202-семейства каталог строку не выставляет.                                                                                                      |
| `windNoiseSuppression`                                                                                                                                        | A3952/A3947/A3955/A3957 на пилоте                                      |      4 | То же ограничение страницы Sound modes.                                                                                                                                                      |
| `windNoiseDetected`                                                                                                                                           | A3955/A3957 на пилоте                                                  |      2 | То же ограничение страницы Sound modes.                                                                                                                                                      |
| `transparencyMode`, `noiseCancelingMode`                                                                                                                      | A3952, A3957 на пилоте                                                 |      4 | То же ограничение страницы Sound modes.                                                                                                                                                      |
| `transportationMode`                                                                                                                                          | A3957 на пилоте                                                        |      1 | То же ограничение страницы Sound modes.                                                                                                                                                      |
| `ancPersonalizedToEarCanal`                                                                                                                                   | A3955 на пилоте                                                        |      1 | То же ограничение страницы Sound modes.                                                                                                                                                      |
| `realTimeAdaptiveNoiseCanceling`                                                                                                                              | D1202, D1202C, обе модульные                                           |      4 | Ядро не декодирует поле как настройку: строки нет в каталоге ни одной из поверхностей. Нужна продуктовая работа или решение владельца.                                                       |
| `spatialAudioMode`                                                                                                                                            | D1202, D1202C, обе модульные                                           |      4 | В каталоге есть только `spatialAudio`; режим не выставлен сессией — `spatialAudioMode: unsupported setting … no session command exposes it`. Нужна продуктовая работа или решение владельца. |
| `autoPlayPause`                                                                                                                                               | A3947, обе модульные                                                   |      2 | Настройка в матрице есть, но ядро не публикует строку каталога ни на CLI, ни в пилоте. Нужна продуктовая работа или решение владельца.                                                       |
| `presetEqualizerProfile`                                                                                                                                      | все шесть, обе поверхности                                             |     12 | Остаётся `missing`: причина уже записана — «No core table exists for `presetEqualizerProfile`». Не менялась.                                                                                 |
| `transparencyMode`, `noiseCancelingMode`, `multiSceneNoiseCanceling`, `windNoiseSuppression`                                                                  | D1202, D1202C, обе поверхности                                         |     16 | Остаётся `missing`: суб-поля не декодированы как настройки. Не менялось.                                                                                                                     |
| `transparencyMode`, `noiseCancelingMode`, `transportationMode`, `environmentDetection` и `transparencyMode`, `noiseCancelingMode`, `multiSceneNoiseCanceling` | A3947 и A3955 на пилоте                                                |      7 | Остаётся `missing`: страница пилота не выставляет эти строки (запись уже зафиксирована в матрице). Не менялось.                                                                              |

Именно 77 `unknown` складываются как 24 флага зарядки + 10 `hostDevice` + 6 `twsStatus` на пилоте

- 8 `manualNoiseCanceling` + 7 `adaptiveNoiseCanceling` + 4 `windNoiseSuppression` на пилоте +
  2 `windNoiseDetected` на пилоте + 4 `transparencyMode`/`noiseCancelingMode` на пилоте +
  1 `transportationMode` + 1 `ancPersonalizedToEarCanal` + 4 `realTimeAdaptiveNoiseCanceling` +
  4 `spatialAudioMode` + 2 `autoPlayPause`; 35 `missing` — 12 `presetEqualizerProfile` +
  16 суб-полей D1202-семейства + 4 суб-поля A3947 + 3 суб-поля A3955. Эти клетки **не** превращены
  в `exception`: owner-approved id для них нет, а неопределённость по правилам гейта — `unknown`, не
  исключение.

## 5. Готовность гейта до и после

| Метрика                             | До (база `d63e75b67`) |            После batch 7 |          Δ |
| ----------------------------------- | --------------------: | -----------------------: | ---------: |
| `verified`                          |                  2493 |                     2844 |       +351 |
| `exception`                         |                   126 |                      126 |          0 |
| `missing`                           |                   113 |                      113 |          0 |
| `unknown`                           |                   671 |                      320 |       −351 |
| Готовность (`verified`+`exception`) |  2619 / 3403 = 77,0 % | 2970 / 3403 = **87,3 %** | +10,3 п.п. |

По поверхностям:

| Поверхность     | До (verified / unknown) | После (verified / unknown) |
| --------------- | ----------------------: | -------------------------: |
| `desktop-pilot` |               659 / 353 |                  815 / 197 |
| `cli`           |               700 / 318 |                  895 / 123 |

`--check` остаётся **красным**: 433 блокирующие строки вместо 784. Это ожидаемо — гейт закрывают
parity-работа R1–R8/Ф0 по всем 40 моделям, а не один PR по шести моделям.

## 6. Проверки

```sh
python -m unittest discover -s scripts/tests -v
python scripts/model_parity_surfaces.py --report
python scripts/model_parity_surfaces.py --check   # намеренно красный: 433 строки
prettier --check docs/*.md
CARGO_TARGET_DIR=... cargo fmt --all --check
CARGO_TARGET_DIR=... cargo test --locked -p openscq30-cli --test device
CARGO_TARGET_DIR=... cargo test --locked -p openscq30-lib -p openscq30-desktop
CARGO_TARGET_DIR=... cargo clippy --locked -p openscq30-lib -p openscq30-desktop -p openscq30-cli --all-targets -- -D warnings
CARGO_TARGET_DIR=... cargo build --locked -p openscq30-desktop --bin openscl4
```

Результаты прогона на этой ветке:

| Команда                                                                                                     | Результат                                                                                               |
| ----------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------- |
| `python -m unittest discover -s scripts/tests -v`                                                           | OK, 111 тестов                                                                                          |
| `python scripts/model_parity_surfaces.py --report`                                                          | 2844 `verified`, 126 `exception`, 113 `missing`, 320 `unknown`; готовность 87,3 %                       |
| `python scripts/model_parity_surfaces.py --check`                                                           | exit 1 — 433 блокирующие строки, это ожидаемо                                                           |
| `prettier --check docs/*.md`                                                                                | OK на LF-копиях в контексте репозитория (`.editorconfig` + LF): все документы чисты, новый включительно |
| `cargo fmt --all --check`                                                                                   | OK                                                                                                      |
| `cargo test --locked -p openscq30-cli --test device`                                                        | 61 passed, 0 failed                                                                                     |
| `cargo test --locked -p openscq30-lib -p openscq30-desktop`                                                 | 883 passed, 0 failed, 2 ignored (desktop 469 + lib 414)                                                 |
| `cargo clippy --locked -p openscq30-lib -p openscq30-desktop -p openscq30-cli --all-targets -- -D warnings` | OK, предупреждений нет                                                                                  |
| `cargo build --locked -p openscq30-desktop --bin openscl4`                                                  | OK                                                                                                      |

Новые тесты зелёные на текущем коде: это characterization-тесты существующего поведения, продукт
не менялся. По CRLF: рабочее дерево Windows использует `core.autocrlf=true`, поэтому прямой
локальный `prettier --check docs/*.md` ругается на переводы строк во всех файлах; проверка на
LF-копиях в контексте репозитория (рядом лежит `.editorconfig`) проходит для всех документов,
включая новый, — этим PR форматирование не ухудшено.

## 7. Что требует продукта или владельца

- `isChargingLeft`/`isChargingRight` — декодировать флаг зарядки в состояние и показать его в
  каталоге и пилоте, либо owner-approved исключение для 24 клеток.
- `hostDevice` — публиковать host device как настройку каталога у A3952/A3947/A3955/A3957 и
  показать information-строку в пилоте, либо owner-approved исключение для 10 клеток.
- `twsStatus` на `desktop-pilot` — information-строка TWS в окне пилота (сейчас флаг живёт
  только в бейдже «1 earbud») или решение владельца, что бейджа достаточно, для 6 клеток.
- Суб-настройки Sound modes на пилоте (`adaptiveNoiseCanceling`, `manualNoiseCanceling`,
  `windNoiseSuppression`, `windNoiseDetected`, `transparencyMode`, `noiseCancelingMode`,
  `transportationMode`, `ancPersonalizedToEarCanal`) — выставить их строками страницы Sound modes
  или решение владельца для 23 клеток (5 + 6 + 4 + 2 + 4 + 1 + 1).
- `realTimeAdaptiveNoiseCanceling` и `spatialAudioMode` у D1202/D1202C — декодировать поле как
  настройку и выставить команду режима пространственного звука, либо owner-approved исключение
  для 8 клеток.
- `autoPlayPause` A3947 — выставить строку каталога и страницы или owner-approved исключение для
  2 клеток.
- `presetEqualizerProfile` и суб-поля D1202-семейства/A3947/A3955 — прежние `missing`: core-таблица
  пресетов и декодирование суб-полей как пользовательских настроек (как и было в отчёте гейта).

## 8. Ссылки

- [Гейт паритета](dedup-parity-gate.md) · [Матрица `model-parity-surfaces.json`](model-parity-surfaces.json)
- [Исключения](model-parity-exceptions.md) · [Входная матрица](model-parity-1.2.json)
- [Пример заполнения A3954](model-parity-fill-a3954.md)
- [Пример заполнения batch 2](model-parity-fill-batch2.md)
- [Пример заполнения batch 3](model-parity-fill-batch3.md)
- [Пример заполнения batch 4](model-parity-fill-batch4.md)
- [Пример заполнения batch 5](model-parity-fill-batch5.md)
- [Пример заполнения batch 6](model-parity-fill-batch6.md)
- [Baseline дедупликации](dedup-baseline.md)
