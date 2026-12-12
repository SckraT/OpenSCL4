# Заполнение паритета batch 5: шесть моделей трёх семейств

**Фаза:** 0.2 плана дедупликации ([#312](https://github.com/SckraT/OpenSCL4/issues/312), план §2).
**База:** `origin/master` `5229bc7416488887d46d0d393aceeee2140c09fc` (merge batch 4, PR #368).
**Ветка:** `codex/parity-fill-batch5`, worktree `D:\OpenSCL4-wt\parity-fill-batch5`,
`CARGO_TARGET_DIR=D:\OpenSCL4-target\parity-fill-batch5`.
**Дата прогона:** 2026-12-12.

Этот документ — пятый пример заполнения модели/семейства в
[`model-parity-surfaces.json`](model-parity-surfaces.json) по правилам
[гейта паритета](dedup-parity-gate.md), после [примера A3954](model-parity-fill-a3954.md),
[примера batch 2](model-parity-fill-batch2.md), [примера batch 3](model-parity-fill-batch3.md)
и [примера batch 4](model-parity-fill-batch4.md). Взяты шесть моделей трёх семейств:
dual-with-peers A3330, A3876 и D1101, separate-identity A3951 и single-with-peers A3035 и A3062.
У каждой 42–47 клеток `unknown` на модульных поверхностях; большая часть подтверждается
существующим поведением каталога и пилота, а семейные различия (paired host и call-жесты,
цветные огни и баланс каналов, отключённые суб-настройки sound modes, packed manual-уровни и
нетабличные флаги Space One) определяют, какие клетки остаются `unknown`.

## 1. Задача и границы

Заполнить клетки `desktop-pilot` и `cli` шести моделей, для которых есть (или добавляется
test-only) доказательство доступности возможности. Не трогать `missing`/`exception`, не
добавлять исключений без owner-approved id, не менять правила гейта, продуктовый код и строки
других моделей. `release-desktop` в этой работе не менялся.

| Модель  | Семейство          | Возможностей | Заполнено | Осталось `unknown` | `missing` |
| ------- | ------------------ | -----------: | --------: | -----------------: | --------: |
| `A3330` | `dualWithPeers`    |           30 |        40 |                  5 |         2 |
| `A3876` | `dualWithPeers`    |           33 |        39 |                  3 |         2 |
| `D1101` | `dualWithPeers`    |           27 |        39 |                  3 |         2 |
| `A3951` | `separateIdentity` |           29 |        33 |                 13 |         2 |
| `A3035` | `singleWithPeers`  |           30 |        32 |                 10 |         6 |
| `A3062` | `singleWithPeers`  |           32 |        33 |                 14 |         6 |

Итого **216 клеток** (105 `desktop-pilot` + 111 `cli`) и 68 оставшихся клеток на этих моделях
(48 `unknown` + 20 `missing`). Выше «возможностей» — строки `demoSettings`; «заполнено» может
быть больше, потому что модель имеет больше клеток, чем строк: у каждой возможности две
модульные поверхности, а `release-desktop` не менялся.

## 2. Методика

1. Список пробелов: `python scripts/model_parity_surfaces.py --report --json`, фильтр по шести
   кодам и статусам `unknown`/`missing`. До работы: 284 клетки — 264 `unknown` (45 у A3330, 42 у
   A3876, 42 у D1101, 46 у A3951, 42 у A3035, 47 у A3062) и 20 `missing`.
2. **CLI** (`cli/tests/device.rs`, поверхность `openscl4 device`). Добавлены три test-only
   characterization-теста, каждый из которых называет модель, её собственные значения
   виртуального responder'а и точный набор каталога:
    - `the_dual_with_peers_batch_five_families_read_and_control_their_confirmed_state` — A3330,
      A3876 и D1101: обе батареи, кейс C30i, пара прошивок, `twsStatus`; блок парных кнопок и
      call-жесты C30i, восемь действий V20i и C50i; `buttonsEnabled`, `dualConnections`,
      `lowBatteryPrompt`, `ldac`, `autoPowerOff`, `voicePrompt`, `gamingMode`, `volumeBalance`;
      подтверждённая запись кривой, сохранённый профиль `Parity` и acknowledged reset у A3330 и
      A3876;
    - `the_separate_identity_batch_five_family_controls_its_confirmed_state` — A3951: обе батареи,
      пара прошивок, `twsStatus`, `ambientSoundMode`; шесть кнопок, `touchTone`, `wearingDetection`,
      `ldac`, запись и подтверждение кривой, профиль и reset;
    - `the_single_with_peers_batch_five_families_confirm_their_mode_controls` — A3035 и A3062:
      батарея и прошивка, `ambientSoundMode`, три флага mode cycle, `doublePress`, high-volume
      limiter (три настройки), `dualConnections`, `voicePrompt`, `powerOnBatteryNotice` (A3035),
      `lowBatteryPrompt` (A3062), `ldac`, `autoPowerOff`; кривая, профиль и записи, подтверждённые
      свежим чтением.
      В `add_demo` добавлены адреса A3062 и D1101; A3330, A3876, A3951 и A3035 уже имели свои,
      поэтому каждый тест открывает собственный виртуальный responder модели.
3. **`desktop-pilot`** (`desktop/src/pilot/*`). Добавлены три test-only теста в модулях пилота,
   повторяющие паттерны batch 2–4:
    - `app_wiring` — батарейные плитки Overview и прошивки About для всех шести моделей:
      состояния берутся из виртуальной сессии, публикуются в headless-окно тем же
      `publish_for_test` и сверяются с точными значениями responder'а; у A3330 третья плитка —
      подтверждённый заряд кейса, у A3035/A3062 единственная плитка — батарея наушников;
    - `app_eq` — подтверждённая кривая и пользовательская правка для всех шести моделей
      (`EqState::available`, `read_only`, `custom_equalizer_curve_writable`, совпадение показанных
      band-значений);
    - `app_settings` — те же каталог-в-страницы правила, из которых строятся страницы пилота:
      Controls (парный блок call-жестов A3330, восемь кнопок A3876/D1101, шесть кнопок A3951,
      mode cycle и double press A3035/A3062), Connections (`dualConnections`), Power
      (`lowBatteryPrompt`, `autoPowerOff`, `voicePrompt`, `powerOnBatteryNotice`), Comfort (limiter
      A3035/A3062, wearing detection A3951, balance A3876), Sound and effects (`ldac`,
      `gamingMode`) и Case (заряд кейса A3330).
      `ambientSoundMode` A3951/A3035/A3062 на пилоте уже был подтверждён существующим семейным
      тестом `app_modes`, поэтому отдельного теста не добавлялось.
4. Честность: на модульных поверхностях записан только `test:` (новый test-only); `source:` не
   использовался как замена проверке. Доказательства не переносились между моделями: каждый тест
   называет модель и её собственные значения. Гейт проверяет доступность, а не протокол (см. §4
   гейта), поэтому там, где каталог модели не выставляет настройку (host device, touch tone
   A3330, суб-настройки sound modes A3951, packaged manual-уровни), клетка остаётся `unknown`, а
   не выдаётся за подтверждённую; корректность записи остаётся на `coreCoverage` и сессионных
   тестах. Продукт не менялся.
5. Записи `missing`/`exception` и 48 клеток без доказательства не менялись: неопределённость по
   правилам гейта остаётся `unknown`, а не превращается в исключение.

## 3. Что заполнено

### 3.1 `cli` (111 клеток)

| Возможности                                                                                                     | Модели                            | Доказательство                                                                                                                                                                                                                                                                       |
| --------------------------------------------------------------------------------------------------------------- | --------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `batteryLevelLeft`, `batteryLevelRight`, `firmwareVersionLeft`, `firmwareVersionRight`                          | A3330, A3876, D1101, A3951        | `test:cli/tests/device.rs::the_dual_with_peers_batch_five_families_read_and_control_their_confirmed_state` / `…::the_separate_identity_batch_five_family_controls_its_confirmed_state` (точные `100%`/`40%`, `60%`/`100%`, `100%`/`10%` и версии `04.27`, `03.15`, `01.28`, `01.80`) |
| `caseBatteryLevel`                                                                                              | A3330                             | `…::the_dual_with_peers_batch_five_families_read_and_control_their_confirmed_state` (точный `40%`)                                                                                                                                                                                   |
| `twsStatus`                                                                                                     | A3330, A3876, D1101, A3951        | те же два теста (подтверждённое `Connected`)                                                                                                                                                                                                                                         |
| `batteryLevel`, `firmwareVersion`                                                                               | A3035, A3062                      | `test:cli/tests/device.rs::the_single_with_peers_batch_five_families_confirm_their_mode_controls` (`100%`/`06.87`, `30%`/`04.39`)                                                                                                                                                    |
| `volumeAdjustments`, `customEqualizerProfile`                                                                   | все шесть                         | семейные тесты (8-полосная кривая записана и прочитана обратно; профиль `Parity` сохранён, появился в каталоге и применён)                                                                                                                                                           |
| `buttonsEnabled`                                                                                                | D1101                             | `…::the_dual_with_peers_batch_five_families_read_and_control_their_confirmed_state` (флаг записан и подтверждён)                                                                                                                                                                     |
| `leftSinglePress`, `rightSinglePress`                                                                           | A3876, D1101                      | тот же тест (оба действия записаны и подтверждены; у A3876 `leftSinglePress` было пустым, у D1101 оба назначены)                                                                                                                                                                     |
| `leftDoublePress`, `rightDoublePress`, `leftTriplePress`, `rightTriplePress`, `leftLongPress`, `rightLongPress` | A3330, A3876, D1101               | те же парные тест-кейсы (каждое действие записано и подтверждено свежим чтением; у A3330 — шесть парных кнопок, у A3876/D1101 — шесть из восьми)                                                                                                                                     |
| `rightDoublePressDuringCall`, `leftLongPressDuringCall`, `rightLongPressDuringCall`                             | A3330                             | `…::the_dual_with_peers_batch_five_families_read_and_control_their_confirmed_state` (действия `AnswerCall`/`DeclineCall` записаны и подтверждены)                                                                                                                                    |
| `leftDoublePress`, `leftLongPress`, `rightSinglePress`, `rightDoublePress`, `rightLongPress`                    | A3951                             | `…::the_separate_identity_batch_five_family_controls_its_confirmed_state` (пять из шести кнопок; `leftSinglePress` на CLI уже был подтверждён ранее тестом `a3951_restores_the_legacy_button_command`)                                                                               |
| `ambientSoundMode`                                                                                              | A3951, A3035, A3062               | `…::the_separate_identity_batch_five_family_controls_its_confirmed_state` / `…::the_single_with_peers_batch_five_families_confirm_their_mode_controls` (`NoiseCanceling`/`Transparency` подтверждены)                                                                                |
| `touchTone`, `wearingDetection`                                                                                 | A3951                             | `…::the_separate_identity_batch_five_family_controls_its_confirmed_state` (запись подтверждена)                                                                                                                                                                                      |
| `doublePress`                                                                                                   | A3062                             | `…::the_single_with_peers_batch_five_families_confirm_their_mode_controls` (каталог и подтверждённое чтение; у A3062 — пустой выбор; у A3035 клетка уже была подтверждена ранее тестом `a3035_double_press_uses_the_legacy_optional_action`)                                         |
| `normalModeInCycle`, `transparencyModeInCycle`, `noiseCancelingModeInCycle`                                     | A3035, A3062                      | тот же тест (запись подтверждена)                                                                                                                                                                                                                                                    |
| `limitHighVolume`, `limitHighVolumeDbLimit`, `limitHighVolumeRefreshRate`                                       | A3035, A3062                      | тот же тест (`true`/`85`/`10s` подтверждены)                                                                                                                                                                                                                                         |
| `dualConnections`                                                                                               | A3330, A3876, D1101, A3035, A3062 | те же тесты (запись подтверждена; у A3330 значение осталось `false`)                                                                                                                                                                                                                 |
| `lowBatteryPrompt`                                                                                              | A3330, D1101, A3062               | парный и single-with-peers тесты (запись подтверждена)                                                                                                                                                                                                                               |
| `ldac`                                                                                                          | A3876, D1101, A3951, A3035, A3062 | тесты семейств (`true`/`false` подтверждены)                                                                                                                                                                                                                                         |
| `autoPowerOff`                                                                                                  | A3876, D1101, A3035, A3062        | тесты семейств (`60m` подтверждён)                                                                                                                                                                                                                                                   |
| `voicePrompt`, `powerOnBatteryNotice`                                                                           | A3035                             | `…::the_single_with_peers_batch_five_families_confirm_their_mode_controls`                                                                                                                                                                                                           |
| `voicePrompt`                                                                                                   | A3876, A3062                      | парный и single-with-peers тесты                                                                                                                                                                                                                                                     |
| `gamingMode`, `volumeBalance`                                                                                   | A3876                             | `…::the_dual_with_peers_batch_five_families_read_and_control_their_confirmed_state` (`true`, `5`)                                                                                                                                                                                    |
| `resetButtonsToDefault`                                                                                         | A3330, A3876, A3951               | тесты семейств (действие принято как acknowledged)                                                                                                                                                                                                                                   |

### 3.2 `desktop-pilot` (105 клеток)

| Возможности                                                                                                     | Модели                            | Доказательство                                                                                                                                                                                     |
| --------------------------------------------------------------------------------------------------------------- | --------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `batteryLevelLeft`, `batteryLevelRight`, `caseBatteryLevel`, `firmwareVersionLeft`, `firmwareVersionRight`      | A3330, A3876, D1101, A3951        | `test:desktop/src/pilot/app_wiring.rs::the_batch_five_families_publish_their_confirmed_batteries_and_firmware` (плитки Overview с точными значениями, кейс — третья плитка, и пара прошивок About) |
| `batteryLevel`, `firmwareVersion`                                                                               | A3035, A3062                      | тот же тест (единственная плитка батареи наушников и прошивки `06.87`/`04.39`)                                                                                                                     |
| `volumeAdjustments`, `customEqualizerProfile`                                                                   | все шесть                         | `test:desktop/src/pilot/app_eq.rs::the_batch_five_families_show_and_can_edit_their_confirmed_curve` (подтверждённая кривая и пользовательская правка)                                              |
| `buttonsEnabled`                                                                                                | A3330, D1101                      | `test:desktop/src/pilot/app_settings.rs::the_batch_five_families_publish_their_confirmed_settings_pages` (строка Controls из общего каталога)                                                      |
| `leftSinglePress`, `rightSinglePress`                                                                           | A3876, D1101                      | тот же тест (строки Controls)                                                                                                                                                                      |
| `leftDoublePress`, `rightDoublePress`, `leftTriplePress`, `rightTriplePress`, `leftLongPress`, `rightLongPress` | A3330, A3876, D1101               | тот же тест (строки Controls; у A3330 — шесть парных кнопок)                                                                                                                                       |
| `leftDoublePressDuringCall` … `rightLongPressDuringCall` (три кнопки)                                           | A3330                             | тот же тест (строки Controls)                                                                                                                                                                      |
| `leftSinglePress` … `rightLongPress` (шесть кнопок)                                                             | A3951                             | тот же тест (строки Controls)                                                                                                                                                                      |
| `touchTone`                                                                                                     | A3951                             | тот же тест (строка Controls)                                                                                                                                                                      |
| `resetButtonsToDefault`                                                                                         | A3330, A3876, A3951               | тот же тест (действие на странице Controls)                                                                                                                                                        |
| `dualConnections`                                                                                               | A3330, A3876, D1101, A3035, A3062 | тот же тест (страница Connections)                                                                                                                                                                 |
| `lowBatteryPrompt`                                                                                              | A3330, D1101, A3062               | тот же тест (страница Power)                                                                                                                                                                       |
| `autoPowerOff`, `voicePrompt`                                                                                   | A3876, D1101, A3035, A3062        | тот же тест (страница Power)                                                                                                                                                                       |
| `powerOnBatteryNotice`                                                                                          | A3035                             | тот же тест (страница Power)                                                                                                                                                                       |
| `limitHighVolume`, `limitHighVolumeDbLimit`, `limitHighVolumeRefreshRate`                                       | A3035, A3062                      | тот же тест (страница Comfort, панель high-volume limiter)                                                                                                                                         |
| `wearingDetection`                                                                                              | A3951                             | тот же тест (страница Comfort)                                                                                                                                                                     |
| `ldac`                                                                                                          | D1101, A3951, A3035, A3062        | тот же тест (страница Sound and effects)                                                                                                                                                           |
| `gamingMode`                                                                                                    | A3876                             | тот же тест (страница Sound and effects)                                                                                                                                                           |
| `caseBatteryLevel`                                                                                              | A3330                             | тот же тест (страница Case) + `app_wiring` (плитка кейса)                                                                                                                                          |
| `doublePress`, `normalModeInCycle`, `transparencyModeInCycle`, `noiseCancelingModeInCycle`                      | A3035, A3062                      | тот же тест (строки Controls и cycle-панель)                                                                                                                                                       |

Новые тесты — только доказательство существующего поведения (characterization): продукт не
менялся, гейт не ослаблялся, все тесты зелёные на текущем коде.

## 4. Что осталось и почему

На шести моделях осталось **68 клеток**: 48 `unknown` и 20 `missing`.

| Строки                                                           | Поверхности                                   | Клеток | Причина                                                                                                                                                                                                                                                 |
| ---------------------------------------------------------------- | --------------------------------------------- | -----: | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `hostDevice`                                                     | A3330, A3876, D1101, A3951, обе модульные     |      8 | У paired-моделей host живёт в `paired.tws.host`, у A3951 — в TWS-состоянии, но ни каталог, ни пилот не выставляют `hostDevice` как настройку (это делают только Legacy-поверхности). Нужна продуктовая работа или решение владельца.                    |
| `twsStatus`                                                      | A3330, A3876, D1101, A3951 на `desktop-pilot` |      4 | Пилот не рисует information-строку TWS: флаг используется только для бейджа «1 earbud» и правила missing-earbud (то же решение, что у batch 3/4). Нужна строка в окне или решение владельца.                                                            |
| `touchTone`                                                      | A3330, обе модульные                          |      2 | Декодер paired-состояния кладёт флаг в `paired.touch_tone`, а каталог читает `state.touch_tone`, поэтому строка не появляется ни в CLI, ни в пилоте. Нужна продуктовая работа (публиковать флаг) или решение владельца.                                 |
| `isChargingLeft`, `isChargingRight`                              | A3951, обе модульные                          |      4 | Декодер separate-identity состояния не заполняет flag зарядки, каталог его не выставляет. Нужна продуктовая работа (декодировать поле) или исключение владельца.                                                                                        |
| `isCharging`                                                     | A3062, обе модульные                          |      2 | Декодер single-with-peers состояния не заполняет `battery_charging`; информационная строка не появляется. Нужна продуктовая работа или решение владельца.                                                                                               |
| `transparencyMode`, `noiseCancelingMode`, `customNoiseCanceling` | A3951, обе модульные                          |      6 | `sound_modes` A3951 декодирует только ambient-режим; суб-настройки не опубликованы как настройки каталога. Нужна продуктовая работа или решение владельца.                                                                                              |
| `manualNoiseCanceling`, `manualTransparency`                     | A3035, A3062, обе модульные                   |      8 | Packed manual-уровни декодируются в `SoundModeControls::A3035`/`A3062`, но каталог не выставляет их как настройки (нет правила `SettingId::ManualNoiseCanceling`/`ManualTransparency` для этих layout). Нужна продуктовая работа или решение владельца. |
| `adaptiveNoiseCanceling`                                         | A3035, A3062, обе модульные                   |      4 | Информационная строка adaptive NC не публикуется каталогом этих моделей. Нужна продуктовая работа или решение владельца.                                                                                                                                |
| `singlePress`                                                    | A3035, A3062, обе модульные                   |      4 | В модульном каталоге нет setting id `singlePress`: модели регистрируют только `doublePress`, а legacy `SinglePress` не имеет каталог-правила. Нужна продуктовая работа или решение владельца.                                                           |
| `autoPlayPause`                                                  | A3035, обе модульные                          |      2 | Модуль `auto_play_pause` зарегистрирован в backend A3035, но каталог не выставляет настройку. Нужна продуктовая работа или решение владельца.                                                                                                           |
| `dolbyAudio`, `sideTone`                                         | A3062, обе модульные                          |      4 | Модули `a3062_dolby_audio` и `a3062_side_tone` зарегистрированы в backend A3062, но каталог не выставляет эти настройки. Нужна продуктовая работа или решение владельца.                                                                                |
| `presetEqualizerProfile`                                         | все шесть, обе поверхности                    |     12 | Остаётся `missing`: причина уже записана — «No core table exists for `presetEqualizerProfile`». Не менялась.                                                                                                                                            |
| `noiseCancelingMode`, `windNoiseSuppression`                     | A3035, A3062, обе поверхности                 |      8 | Остаётся `missing`: причина уже записана — «not decoded as user settings». Не менялась.                                                                                                                                                                 |

Именно 48 `unknown` складываются как 8 `hostDevice` + 4 `twsStatus` на пилоте + 2 `touchTone`
A3330 + 6 флагов зарядки A3951/A3062 + 6 суб-настроек sound modes A3951 + 8 manual-уровней
A3035/A3062 + 4 `adaptiveNoiseCanceling` + 4 `singlePress` + 2 `autoPlayPause` A3035 + 4
`dolbyAudio`/`sideTone` A3062; 20 `missing` — 12 `presetEqualizerProfile` + 8
`noiseCancelingMode`/`windNoiseSuppression` A3035/A3062. Эти клетки **не** превращены в
`exception`: owner-approved id для них нет, а неопределённость по правилам гейта — `unknown`,
не исключение.

## 5. Готовность гейта до и после

| Метрика                             | До (база `5229bc741`) |            После batch 5 |         Δ |
| ----------------------------------- | --------------------: | -----------------------: | --------: |
| `verified`                          |                  1989 |                     2205 |      +216 |
| `exception`                         |                   126 |                      126 |         0 |
| `missing`                           |                   113 |                      113 |         0 |
| `unknown`                           |                  1175 |                      959 |      −216 |
| Готовность (`verified`+`exception`) |  2115 / 3403 = 62,2 % | 2331 / 3403 = **68,5 %** | +6,3 п.п. |

По поверхностям:

| Поверхность     | До (verified / unknown) | После (verified / unknown) |
| --------------- | ----------------------: | -------------------------: |
| `desktop-pilot` |               419 / 593 |                  524 / 488 |
| `cli`           |               436 / 582 |                  547 / 471 |

`--check` остаётся **красным**: 1072 блокирующие строки вместо 1288. Это ожидаемо — гейт
закрывают parity-работа R1–R8/Ф0 по всем 40 моделям, а не один PR по шести моделям.

## 6. Проверки

```sh
python -m unittest discover -s scripts/tests -v
python scripts/model_parity_surfaces.py --report
python scripts/model_parity_surfaces.py --check   # намеренно красный: 1072 строки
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
| `python scripts/model_parity_surfaces.py --report`                                                          | 2205 `verified`, 126 `exception`, 113 `missing`, 959 `unknown`; готовность 68,5 %                       |
| `python scripts/model_parity_surfaces.py --check`                                                           | exit 1 — 1072 блокирующие строки, это ожидаемо                                                          |
| `prettier --check docs/*.md`                                                                                | OK на LF-копиях в контексте репозитория (`.editorconfig` + LF): все документы чисты, новый включительно |
| `cargo fmt --all --check`                                                                                   | OK                                                                                                      |
| `cargo test --locked -p openscq30-cli --test device`                                                        | 51 passed, 0 failed                                                                                     |
| `cargo test --locked -p openscq30-lib -p openscq30-desktop`                                                 | 877 passed, 0 failed, 2 ignored (lib 414 + desktop 463)                                                 |
| `cargo clippy --locked -p openscq30-lib -p openscq30-desktop -p openscq30-cli --all-targets -- -D warnings` | OK, предупреждений нет                                                                                  |
| `cargo build --locked -p openscq30-desktop --bin openscl4`                                                  | OK                                                                                                      |

Новые тесты зелёные на текущем коде: это characterization-тесты существующего поведения, продукт
не менялся. По CRLF: рабочее дерево Windows использует `core.autocrlf=true`, поэтому прямой
локальный `prettier --check docs/*.md` ругается на переводы строк во всех файлах; проверка на
LF-копиях в контексте репозитория (рядом лежит `.editorconfig`) проходит для всех документов,
включая новый, — этим PR форматирование не ухудшено.

## 7. Что требует продукта или владельца

- `hostDevice` — публиковать host device как настройку каталога у A3330/A3876/D1101/A3951 и
  показать information-строку в пилоте, либо owner-approved исключение для 8 клеток.
- `twsStatus` на `desktop-pilot` — information-строка TWS в окне пилота (сейчас флаг живёт
  только в бейдже «1 earbud») или решение владельца, что бейджа достаточно, для 4 клеток.
- `touchTone` A3330 — публиковать пару-флаг в `state.touch_tone` (сейчас он только в
  `paired.touch_tone`), либо решение владельца.
- `isCharging` A3951/A3062 — декодировать флаг зарядки и показать его в каталоге/пилоте, либо
  owner-approved исключение для 6 клеток.
- Суб-настройки sound modes A3951 (`transparencyMode`, `noiseCancelingMode`,
  `customNoiseCanceling`) и packed manual-уровни A3035/A3062 — выставить их как настройки
  каталога, либо решение владельца для 6 и 8 клеток.
- `adaptiveNoiseCanceling`, `singlePress`, `autoPlayPause` A3035, `dolbyAudio`/`sideTone` A3062 —
  setting id и каталог-правила, либо решение владельца для 4, 4, 2 и 4 клеток.
- `presetEqualizerProfile` и A3035/A3062 sub-поля — прежние `missing`: core-таблица пресетов и
  декодирование sub-полей как пользовательских настроек (как и было в отчёте гейта).

## 8. Ссылки

- [Гейт паритета](dedup-parity-gate.md) · [Матрица `model-parity-surfaces.json`](model-parity-surfaces.json)
- [Исключения](model-parity-exceptions.md) · [Входная матрица](model-parity-1.2.json)
- [Пример заполнения A3954](model-parity-fill-a3954.md)
- [Пример заполнения batch 2](model-parity-fill-batch2.md)
- [Пример заполнения batch 3](model-parity-fill-batch3.md)
- [Пример заполнения batch 4](model-parity-fill-batch4.md)
- [Baseline дедупликации](dedup-baseline.md)
