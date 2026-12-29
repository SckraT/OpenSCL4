# Заполнение паритета batch 6: шесть моделей двух семейств

**Фаза:** 0.2 плана дедупликации ([#312](https://github.com/SckraT/OpenSCL4/issues/312), план §2).
**База:** `origin/master` `25c94331fe87b6f0e6ea1539cfbb5be33dc3f19b` (merge batch 5, PR #369).
**Ветка:** `codex/parity-fill-batch6`, worktree `D:\OpenSCL4-wt\parity-fill-batch6`,
`CARGO_TARGET_DIR=D:\OpenSCL4-target\parity-fill-batch6`.
**Дата прогона:** 2026-12-12.

Этот документ — шестой пример заполнения модели/семейства в
[`model-parity-surfaces.json`](model-parity-surfaces.json) по правилам
[гейта паритета](dedup-parity-gate.md), после [примера A3954](model-parity-fill-a3954.md) и
[примеров batch 2](model-parity-fill-batch2.md)–[batch 5](model-parity-fill-batch5.md). Взяты
шесть моделей двух семейств: dual-state DRC A3933 (Life Note 3) и A3939 (Life P3) и
dual-with-peers A3953 (Liberty 4), A3936 (Space A40), A3968 (Sport X20) и A3959 (P30i).
У каждой 52–63 клетки `unknown` на модульных поверхностях; большая часть подтверждается
существующим каталогом, поведением пилота и новыми test-only характеризационными тестами, а
семейные различия (общий четырёхбайтовый ambient-блок с суб-режимами только у A3933/A3939,
шестибайтовые sound modes A3936/A3968, DRC-эквалайзер и adaptive/multi-scene P30i, spatial
audio и press sensitivity Liberty 4, отсутствие reset у A3968) определяют, какие клетки
остаются `unknown`.

## 1. Задача и границы

Заполнить клетки `desktop-pilot` и `cli` шести моделей, для которых есть (или добавляется
test-only) доказательство доступности возможности. Не трогать `missing`/`exception`, не
добавлять исключений без owner-approved id, не менять правила гейта, продуктовый код и строки
других моделей. `release-desktop` в этой работе не менялся.

| Модель  | Семейство       | Возможностей | Заполнено | Осталось `unknown` | `missing` |
| ------- | --------------- | -----------: | --------: | -----------------: | --------: |
| `A3933` | `dualState`     |           32 |        45 |                  7 |         2 |
| `A3939` | `dualState`     |           32 |        45 |                  7 |         2 |
| `A3953` | `dualWithPeers` |           40 |        52 |                  8 |         2 |
| `A3936` | `dualWithPeers` |           39 |        50 |                 13 |         2 |
| `A3968` | `dualWithPeers` |           37 |        48 |                 13 |         2 |
| `A3959` | `dualWithPeers` |           41 |        48 |                 12 |         4 |

Итого **288 клеток** (135 `desktop-pilot` + 153 `cli`) и 74 оставшихся клетки на этих моделях
(60 `unknown` + 14 `missing`). Выше «возможностей» — строки `demoSettings`; «заполнено» может
быть больше, потому что у каждой возможности две модульные поверхности, а `release-desktop` не
менялся.

## 2. Методика

1. Список пробелов: `python scripts/model_parity_surfaces.py --report --json`, фильтр по шести
   кодам и статусам `unknown`/`missing`. До работы: 362 клетки — 348 `unknown` (52 у A3933, 52 у
   A3939, 60 у A3953, 61 у A3968, 60 у A3959, 63 у A3936) и 14 `missing`.
2. **CLI** (`cli/tests/device.rs`, поверхность `openscl4 device`). Добавлены пять test-only
   characterization-тестов, каждый из которых называет модель, её собственные значения
   виртуального responder'а и точный набор каталога:
    - `the_dual_state_drc_batch_six_families_read_and_control_their_confirmed_state` — A3933 и
      A3939: обе батареи, кейс, пара прошивок, `twsStatus`, `ambientSoundMode` и его
      NC/transparency суб-режимы, три флага mode cycle, шесть кнопок, `touchTone`, `gamingMode`,
      `wearingDetection`, кривая; подтверждённая запись всех перечисленных строк, кроме cycle и
      `wearingDetection` (responder не применяет их запись — строки подтверждаются чтением);
      сохранение и применение профиля `Parity`; acknowledged reset;
    - `the_dual_with_peers_batch_six_liberty_four_controls_its_confirmed_state` — A3953: обе
      батареи, кейс, прошивки, `twsStatus`, ambient-режим и `windNoiseSuppression`, три cycle,
      шесть press-действий (включая triple), `spatialAudio`/`spatialAudioMode`/
      `spatialAudioMusicMode`, wear/prompt/LDAC/power-строки, `pressSensitivity`, multipoint,
      кривая, профиль и reset — все записи подтверждены свежим чтением;
    - `the_space_a40_batch_six_family_reads_its_confirmed_state` — A3936: обе батареи, кейс,
      прошивки, `twsStatus`, ambient-режим, NC/transparency/manual-суб-настройки, wind suppression
      и `windNoiseDetected`, `adaptiveNoiseCanceling`, три cycle, шесть кнопок, `touchTone`,
      `gamingMode`, `ldac`, multipoint, `autoPowerOff`, кривая; записи подтверждены, кроме cycle и
      кривой (responder не применяет их запись); сохранение профиля; acknowledged reset;
    - `the_sport_x20_batch_six_family_reads_its_confirmed_state` — A3968: тот же шестибайтовый
      набор со своими значениями, `surroundSound` вместо gaming/LDAC и без reset; записи
      подтверждены, кроме cycle и кривой; сохранение профиля;
    - `the_p30i_batch_six_family_controls_its_confirmed_state` — A3959: обе батареи, прошивки,
      `twsStatus`, ambient-режим, `noiseCancelingMode`/`manualNoiseCanceling`/
      `multiSceneNoiseCanceling`, adaptive-чтения, wind detection/suppression, три cycle, восемь
      кнопок, `touchTone`, prompt, `surroundSound`, `autoPowerOff`, кривая; записи подтверждены,
      кроме восьми button-действий (responder не применяет их запись — строки подтверждаются
      чтением); профиль и reset.
      В `add_demo` добавлены адреса A3933, A3939 и A3968; A3953, A3959 и A3936 уже имели свои,
      поэтому каждый тест открывает собственный виртуальный responder модели.
3. **`desktop-pilot`** (`desktop/src/pilot/*`). Добавлены три test-only теста в модулях пилота,
   повторяющие паттерны batch 2–5:
    - `app_wiring` — батарейные плитки Overview и прошивки About для всех шести моделей:
      состояния берутся из виртуальной сессии, публикуются в headless-окно тем же
      `publish_for_test` и сверяются с точными значениями responder'а; у A3933/A3939/A3953/
      A3936/A3968 третья плитка — заряд кейса, у A3959 — две батареи наушников;
    - `app_eq` — подтверждённая кривая и пользовательская правка для всех шести моделей
      (`EqState::available`, `read_only`, `custom_equalizer_curve_writable`, совпадение показанных
      band-значений);
    - `app_settings` — те же каталог-в-страницы правила, из которых строятся страницы пилота:
      Controls (шесть кнопок A3933/A3939/A3936/A3968, шесть с triple у A3953, восемь у A3959,
      cycle-флаги, `touchTone`, `resetButtonsToDefault`), Connections (`dualConnections`), Power
      (`lowBatteryPrompt`, `autoPowerOff`), Comfort (`wearingDetection`, `wearingTone`),
      Sound and effects (`gamingMode`, `ldac`, `surroundSound`, spatial audio A3953) и Other
      (`ambientSoundPrompt`, `pressSensitivity` A3953), Case (заряд кейса). `ambientSoundMode`
      A3933/A3939 на пилоте уже подтверждён существующим семейным тестом `app_modes`
      (`the_shared_ambient_models_offer_and_confirm_both_sub_modes`); у A3936/A3968 и
      A3953/A3959 его подтверждают существующие `app_modes`-тесты, поэтому отдельного теста не
      добавлялось.
4. Честность: на модульных поверхностях записан только `test:` (новый test-only); `source:` не
   использовался как замена проверке. Доказательства не переносились между моделями: каждый тест
   называет модель и её собственные значения. Гейт проверяет доступность, а не протокол (см. §4
   гейта), поэтому там, где виртуальный responder не применяет запись (cycle-флаги
   A3933/A3939/A3936/A3968, `wearingDetection` A3933/A3939, восемь кнопок A3959, кривая и
   применение профиля A3936/A3968), тест подтверждает каталог и подтверждённое чтение, а не
   выдуманный write; корректность записи остаётся на `coreCoverage` и сессионных тестах. Продукт
   не менялся.
5. Записи `missing`/`exception` и 74 клетки без доказательства не менялись: неопределённость по
   правилам гейта остаётся `unknown`, а не превращается в исключение.

## 3. Что заполнено

### 3.1 `cli` (153 клетки)

| Возможности                                                                                                                                                                               | Модели                            | Доказательство                                                                                                                                                                     |
| ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `batteryLevelLeft`, `batteryLevelRight`, `caseBatteryLevel`, `firmwareVersionLeft`, `firmwareVersionRight`                                                                                | A3933, A3939, A3953, A3936, A3968 | семейные тесты (точные `0%`/`40%`/`60%`/`80%`/`100%`-значения и версии `00.00`, `03.23`, `04.19`, `01.65`)                                                                         |
| `batteryLevelLeft`, `batteryLevelRight`, `firmwareVersionLeft`, `firmwareVersionRight`                                                                                                    | A3959                             | `test:cli/tests/device.rs::the_p30i_batch_six_family_controls_its_confirmed_state` (`50%`/`60%`, `01.64`)                                                                          |
| `twsStatus`                                                                                                                                                                               | все шесть                         | семейные тесты (подтверждённое `Connected`)                                                                                                                                        |
| `ambientSoundMode`                                                                                                                                                                        | A3933, A3939, A3953, A3959        | семейные тесты (`NoiseCanceling`/`Normal` записаны и подтверждены)                                                                                                                 |
| `noiseCancelingMode`, `transparencyMode`                                                                                                                                                  | A3933, A3939                      | `…::the_dual_state_drc_batch_six_families_read_and_control_their_confirmed_state` (суб-режимы записаны и подтверждены)                                                             |
| `noiseCancelingMode`, `transparencyMode`, `manualNoiseCanceling`, `adaptiveNoiseCanceling`, `windNoiseDetected`, `windNoiseSuppression`                                                   | A3936, A3968                      | `…::the_space_a40_batch_six_family_reads_its_confirmed_state` / `…::the_sport_x20_batch_six_family_reads_its_confirmed_state` (чтение подтверждено; записываемые строки — записью) |
| `noiseCancelingMode`, `manualNoiseCanceling`, `multiSceneNoiseCanceling`, `adaptiveNoiseCanceling`, `adaptiveNoiseCancelingSensitivityLevel`, `windNoiseDetected`, `windNoiseSuppression` | A3959                             | `…::the_p30i_batch_six_family_controls_its_confirmed_state` (adaptive/wind — чтение; остальные строки — подтверждённой записью)                                                    |
| `windNoiseSuppression`                                                                                                                                                                    | A3953                             | `…::the_dual_with_peers_batch_six_liberty_four_controls_its_confirmed_state` (запись подтверждена)                                                                                 |
| `volumeAdjustments`, `customEqualizerProfile`                                                                                                                                             | все шесть                         | семейные тесты (8-полосная кривая, профиль `Parity`; у A3936/A3968 сохранение подтверждено, применение не повторяется responder'ом)                                                |
| `normalModeInCycle`, `transparencyModeInCycle`, `noiseCancelingModeInCycle`                                                                                                               | все шесть                         | семейные тесты (у A3933/A3939/A3936/A3968 — подтверждённое чтение, у A3953/A3959 — запись)                                                                                         |
| `leftSinglePress` … `rightLongPress` (шесть кнопок)                                                                                                                                       | A3933, A3939, A3936, A3968        | семейные тесты (записи подтверждены; у A3968 `leftSinglePress`/`rightSinglePress` были `null`)                                                                                     |
| `leftSinglePress` … `rightTriplePress` (шесть press-действий)                                                                                                                             | A3953                             | `…::the_dual_with_peers_batch_six_liberty_four_controls_its_confirmed_state` (записи подтверждены)                                                                                 |
| `leftSinglePress` … `rightLongPress` (восемь кнопок)                                                                                                                                      | A3959                             | `…::the_p30i_batch_six_family_controls_its_confirmed_state` (восемь действий подтверждены чтением; responder не применяет запись)                                                  |
| `resetButtonsToDefault`                                                                                                                                                                   | A3933, A3939, A3953, A3936, A3959 | семейные тесты (действие принято как acknowledged; у A3968 reset-возможности нет)                                                                                                  |
| `touchTone`                                                                                                                                                                               | A3933, A3939, A3936, A3968, A3959 | семейные тесты (запись подтверждена)                                                                                                                                               |
| `gamingMode`                                                                                                                                                                              | A3933, A3939, A3936               | семейные тесты (запись `true` подтверждена)                                                                                                                                        |
| `wearingDetection`                                                                                                                                                                        | A3933, A3939, A3953               | семейные тесты (у A3933/A3939 — подтверждённое чтение, у A3953 — запись)                                                                                                           |
| `wearingTone`, `ambientSoundPrompt`, `pressSensitivity`                                                                                                                                   | A3953                             | `…::the_dual_with_peers_batch_six_liberty_four_controls_its_confirmed_state` (записи подтверждены)                                                                                 |
| `spatialAudio`, `spatialAudioMode`, `spatialAudioMusicMode`                                                                                                                               | A3953                             | тот же тест (`true`/`Movie`/`HeadTracking` подтверждены)                                                                                                                           |
| `ldac`                                                                                                                                                                                    | A3953, A3936                      | семейные тесты (запись подтверждена)                                                                                                                                               |
| `dualConnections`, `autoPowerOff`                                                                                                                                                         | A3953, A3936, A3968, A3959        | семейные тесты (запись подтверждена)                                                                                                                                               |
| `lowBatteryPrompt`                                                                                                                                                                        | A3953, A3959                      | семейные тесты (запись подтверждена)                                                                                                                                               |
| `surroundSound`                                                                                                                                                                           | A3968, A3959                      | семейные тесты (запись подтверждена)                                                                                                                                               |

### 3.2 `desktop-pilot` (135 клеток)

| Возможности                                                                                                | Модели                            | Доказательство                                                                                                                                                                                    |
| ---------------------------------------------------------------------------------------------------------- | --------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `batteryLevelLeft`, `batteryLevelRight`, `caseBatteryLevel`, `firmwareVersionLeft`, `firmwareVersionRight` | A3933, A3939, A3953, A3936, A3968 | `test:desktop/src/pilot/app_wiring.rs::the_batch_six_families_publish_their_confirmed_batteries_and_firmware` (плитки Overview с точными значениями, кейс — третья плитка, и пара прошивок About) |
| `batteryLevelLeft`, `batteryLevelRight`, `firmwareVersionLeft`, `firmwareVersionRight`                     | A3959                             | тот же тест (две плитки батарей наушников и прошивки `01.64`)                                                                                                                                     |
| `volumeAdjustments`, `customEqualizerProfile`                                                              | все шесть                         | `test:desktop/src/pilot/app_eq.rs::the_batch_six_families_show_and_can_edit_their_confirmed_curve` (подтверждённая кривая и пользовательская правка)                                              |
| `ambientSoundMode`                                                                                         | A3933, A3939                      | `test:desktop/src/pilot/app_modes.rs::the_shared_ambient_models_offer_and_confirm_both_sub_modes` (плитки и подтверждённая запись режима уже покрыты существующим тестом)                         |
| `leftSinglePress` … `rightLongPress` (шесть кнопок), cycle-флаги, `touchTone`, `resetButtonsToDefault`     | A3933, A3939, A3936, A3968        | `test:desktop/src/pilot/app_settings.rs::the_batch_six_families_publish_their_confirmed_settings_pages` (строки Controls из общего каталога)                                                      |
| шесть press-действий A3953 и восемь A3959, их cycle-флаги, `touchTone`, `resetButtonsToDefault`            | A3953, A3959                      | тот же тест (строки Controls)                                                                                                                                                                     |
| `dualConnections`                                                                                          | A3953, A3936, A3968, A3959        | тот же тест (страница Connections)                                                                                                                                                                |
| `lowBatteryPrompt`                                                                                         | A3953, A3959                      | тот же тест (страница Power)                                                                                                                                                                      |
| `autoPowerOff`                                                                                             | A3953, A3936, A3968, A3959        | тот же тест (страница Power)                                                                                                                                                                      |
| `wearingDetection`                                                                                         | A3933, A3939, A3953               | тот же тест (страница Comfort)                                                                                                                                                                    |
| `wearingTone`                                                                                              | A3953                             | тот же тест (страница Comfort)                                                                                                                                                                    |
| `gamingMode`, `ldac`                                                                                       | A3933, A3939, A3936               | тот же тест (страница Sound and effects)                                                                                                                                                          |
| `gamingMode`, `surroundSound`                                                                              | A3959                             | тот же тест (страница Sound and effects)                                                                                                                                                          |
| `surroundSound`                                                                                            | A3968                             | тот же тест (страница Sound and effects)                                                                                                                                                          |
| `spatialAudio`, `spatialAudioMode`, `spatialAudioMusicMode`, `ldac`                                        | A3953                             | тот же тест (страница Sound and effects)                                                                                                                                                          |
| `ambientSoundPrompt`, `pressSensitivity`                                                                   | A3953                             | тот же тест (страница Other)                                                                                                                                                                      |
| `caseBatteryLevel`                                                                                         | A3933, A3939, A3953, A3936, A3968 | тот же тест (страница Case) + `app_wiring` (плитка кейса)                                                                                                                                         |

Новые тесты — только доказательство существующего поведения (characterization): продукт не
менялся, гейт не ослаблялся, все тесты зелёные на текущем коде.

## 4. Что осталось и почему

На шести моделях осталось **74 клетки**: 60 `unknown` и 14 `missing`.

| Строки                                                                                                                                  | Поверхности                     | Клеток | Причина                                                                                                                                                                                                                                               |
| --------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------- | -----: | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `hostDevice`                                                                                                                            | все шесть, обе модульные        |     12 | Каталог не выставляет host device как настройку: у paired-моделей host живёт в `paired.tws.host`, пилот не рисует information-строку. Нужна продуктовая работа или решение владельца.                                                                 |
| `isChargingLeft`, `isChargingRight`                                                                                                     | все шесть, обе модульные        |     24 | Состояние этих моделей не декодирует флаг зарядки в каталог: строки зарядки не появляются ни в CLI, ни в пилоте. Нужна продуктовая работа (декодировать поле) или owner-approved исключение.                                                          |
| `twsStatus`                                                                                                                             | все шесть на `desktop-pilot`    |      6 | Пилот не рисует information-строку TWS: флаг используется только для бейджа «1 earbud» и правила missing-earbud (то же решение, что у batch 3/4/5). Нужна строка в окне или решение владельца.                                                        |
| `transparencyMode`, `noiseCancelingMode`, `manualNoiseCanceling`, `windNoiseSuppression`, `adaptiveNoiseCanceling`, `windNoiseDetected` | A3936, A3968 на `desktop-pilot` |     12 | Sound modes-страница пилота рисует плитки и суб-режимы только общего четырёхбайтового блока; у шестибайтовых семейств `ModesState::rows()` пуст, поэтому эти строки каталога на страницу не попадают. Нужна продуктовая работа или решение владельца. |
| `manualNoiseCanceling`, `windNoiseSuppression`, `adaptiveNoiseCanceling`, `windNoiseDetected`, `adaptiveNoiseCancelingSensitivityLevel` | A3959 на `desktop-pilot`        |      5 | То же ограничение страницы Sound modes: каталог эти строки выставляет, но страница их не рисует (у P30i нет общего суб-режимного блока). Нужна продуктовая работа или решение владельца.                                                              |
| `windNoiseSuppression`                                                                                                                  | A3953 на `desktop-pilot`        |      1 | То же ограничение: Liberty 4 подтверждает режим и курс, но wind suppression не выставляется строкой Sound modes-страницы. Нужна продуктовая работа или решение владельца.                                                                             |
| `presetEqualizerProfile`                                                                                                                | все шесть, обе поверхности      |     12 | Остаётся `missing`: причина уже записана — «No core table exists for `presetEqualizerProfile`». Не менялась.                                                                                                                                          |
| `noiseCancelingMode`, `multiSceneNoiseCanceling`                                                                                        | A3959 на `desktop-pilot`        |      2 | Остаётся `missing`: причина уже записана — «not offered as rows by this page yet». Не менялась.                                                                                                                                                       |

Именно 60 `unknown` складываются как 12 `hostDevice` + 24 флага зарядки + 6 `twsStatus` на
пилоте + 12 суб-настроек шестибайтовых семейств A3936/A3968 + 5 суб-настроек A3959 +
1 `windNoiseSuppression` A3953; 14 `missing` — 12 `presetEqualizerProfile` + 2 суб-поля A3959.
Эти клетки **не** превращены в `exception`: owner-approved id для них нет, а неопределённость по
правилам гейта — `unknown`, не исключение.

## 5. Готовность гейта до и после

| Метрика                             | До (база `25c94331f`) |            После batch 6 |         Δ |
| ----------------------------------- | --------------------: | -----------------------: | --------: |
| `verified`                          |                  2205 |                     2493 |      +288 |
| `exception`                         |                   126 |                      126 |         0 |
| `missing`                           |                   113 |                      113 |         0 |
| `unknown`                           |                   959 |                      671 |      −288 |
| Готовность (`verified`+`exception`) |  2331 / 3403 = 68,5 % | 2619 / 3403 = **77,0 %** | +8,5 п.п. |

По поверхностям:

| Поверхность     | До (verified / unknown) | После (verified / unknown) |
| --------------- | ----------------------: | -------------------------: |
| `desktop-pilot` |               524 / 488 |                  659 / 353 |
| `cli`           |               547 / 471 |                  700 / 318 |

`--check` остаётся **красным**: 784 блокирующие строки вместо 1072. Это ожидаемо — гейт
закрывают parity-работа R1–R8/Ф0 по всем 40 моделям, а не один PR по шести моделям.

## 6. Проверки

```sh
python -m unittest discover -s scripts/tests -v
python scripts/model_parity_surfaces.py --report
python scripts/model_parity_surfaces.py --check   # намеренно красный: 784 строки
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
| `python scripts/model_parity_surfaces.py --report`                                                          | 2493 `verified`, 126 `exception`, 113 `missing`, 671 `unknown`; готовность 77,0 %                       |
| `python scripts/model_parity_surfaces.py --check`                                                           | exit 1 — 784 блокирующие строки, это ожидаемо                                                           |
| `prettier --check docs/*.md`                                                                                | OK на LF-копиях в контексте репозитория (`.editorconfig` + LF): все документы чисты, новый включительно |
| `cargo fmt --all --check`                                                                                   | OK                                                                                                      |
| `cargo test --locked -p openscq30-cli --test device`                                                        | 56 passed, 0 failed                                                                                     |
| `cargo test --locked -p openscq30-lib -p openscq30-desktop`                                                 | 880 passed, 0 failed, 2 ignored (desktop 466 + lib 414)                                                 |
| `cargo clippy --locked -p openscq30-lib -p openscq30-desktop -p openscq30-cli --all-targets -- -D warnings` | OK, предупреждений нет                                                                                  |
| `cargo build --locked -p openscq30-desktop --bin openscl4`                                                  | OK                                                                                                      |

Новые тесты зелёные на текущем коде: это characterization-тесты существующего поведения, продукт
не менялся. По CRLF: рабочее дерево Windows использует `core.autocrlf=true`, поэтому прямой
локальный `prettier --check docs/*.md` ругается на переводы строк во всех файлах; проверка на
LF-копиях в контексте репозитория (рядом лежит `.editorconfig`) проходит для всех документов,
включая новый, — этим PR форматирование не ухудшено.

## 7. Что требует продукта или владельца

- `hostDevice` — публиковать host device как настройку каталога у всех шести моделей и показать
  information-строку в пилоте, либо owner-approved исключение для 12 клеток.
- `isChargingLeft`/`isChargingRight` — декодировать флаг зарядки и показать его в каталоге и
  пилоте, либо owner-approved исключение для 24 клеток.
- `twsStatus` на `desktop-pilot` — information-строка TWS в окне пилота (сейчас флаг живёт
  только в бейдже «1 earbud») или решение владельца, что бейджа достаточно, для 6 клеток.
- Суб-настройки Sound modes A3936/A3968/A3959/A3953 (`transparencyMode`, `noiseCancelingMode`,
  `manualNoiseCanceling`, `windNoiseSuppression`, `adaptiveNoiseCanceling`, `windNoiseDetected`,
  `adaptiveNoiseCancelingSensitivityLevel`) — выставить их строками страницы Sound modes пилота
  или решение владельца для 18 клеток; у A3959 `noiseCancelingMode`/`multiSceneNoiseCanceling`
  остаются `missing` по прежней записи.
- `presetEqualizerProfile` и A3959 sub-поля — прежние `missing`: core-таблица пресетов и
  декодирование суб-полей как пользовательских настроек (как и было в отчёте гейта).

## 8. Ссылки

- [Гейт паритета](dedup-parity-gate.md) · [Матрица `model-parity-surfaces.json`](model-parity-surfaces.json)
- [Исключения](model-parity-exceptions.md) · [Входная матрица](model-parity-1.2.json)
- [Пример заполнения A3954](model-parity-fill-a3954.md)
- [Пример заполнения batch 2](model-parity-fill-batch2.md)
- [Пример заполнения batch 3](model-parity-fill-batch3.md)
- [Пример заполнения batch 4](model-parity-fill-batch4.md)
- [Пример заполнения batch 5](model-parity-fill-batch5.md)
- [Baseline дедупликации](dedup-baseline.md)
