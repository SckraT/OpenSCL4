# Заполнение паритета A3954: пилот и CLI

**Фаза:** 0.2 плана дедупликации ([#312](https://github.com/SckraT/OpenSCL4/issues/312), план §2).
**База:** `origin/master` `bbcd022e885f8a55d90e95f1426bce0e7a97a32e` (после parity gate).
**Ветка:** `codex/parity-fill-a3954`, worktree `D:\OpenSCL4-wt\parity-fill-a3954`,
`CARGO_TARGET_DIR=D:\OpenSCL4-target\parity-fill-a3954`.
**Дата прогона:** 2026-12-12.

Этот документ — пример заполнения одной модели в
[`model-parity-surfaces.json`](model-parity-surfaces.json) по правилам
[гейта паритета](dedup-parity-gate.md). A3954 выбран потому, что это виртуальный
responder, на котором уже стоят и пилотные тесты, и UIA-прогон `304`; поэтому его
строки можно подтвердить существующими `test:`/`run:` доказательствами, не ослабляя
гейт и не меняя продукт.

## 1. Задача и границы

Заполнить **все** клетки `desktop-pilot` и `cli` модели A3954, для которых в коде,
тестах или закоммиченном evidence уже есть доказательство доступности возможности.
Остальное оставить `unknown`/`missing`, не выдумывая верификацию, не добавляя
исключений без owner-approved id и не меняя правила гейта или строки других моделей.

Модель: `A3954` (`Liberty 4 Pro`), `dualWithPeers`; в `demoSettings`
[`model-parity-1.2.json`](model-parity-1.2.json) — 59 возможностей: 15 `information`,
43 `controls` и 1 `actions`.

## 2. Методика

1. Список пробелов: `python scripts/model_parity_surfaces.py --report --json`,
   фильтр по `model == "A3954"` и `status` ∈ `{unknown, missing}`.
   До работы: 24 `unknown` + 1 `missing` на `desktop-pilot`, 43 `unknown` + 1 `missing`
   на `cli`.
2. Источники доказательств по правилам гейта (только `test:`/`run:` как основное
   доказательство на модульных поверхностях; `source:`/`doc:` — только дополнение):
    - **UIA-прогон пилота `304`.** `docs/evidence/304-app-check-en-checks.txt` — лог
      пилотного сценария `scripts/pilot-app-check.ps1` на виртуальном Liberty 4 Pro
      (без Bluetooth). Из него взяты конкретные строки `PASS` о батареях Overview,
      строке прошивки About, пользовательской кривой Equalizer и acknowledged-reset
      страницы Controls. `run:` указывает только на сам лог прогона, не на обзорные
      документы (`304-appwindow-coverage.md` и т. п. не используются).
    - **Тесты пилота** (`desktop/src/pilot/*`): для 12 жестов не было теста, который
      называет каждый id, поэтому добавлен один test-only тест
      `the_a3954_controls_page_lists_every_confirmed_gesture_and_the_reset`
      (`app_wiring.rs`); для пользовательской кривой дополнительно используется
      существующий `the_visible_curve_is_the_confirmed_one_and_starts_as_a_custom_edit`
      (`app_eq.rs`).
    - **Тесты CLI** (`cli/tests/device.rs`) — поверхность `openscl4 device`:
      `list-settings`/`setting` на модульной сессии. Существующие тесты покрывали лишь
      часть id, поэтому добавлены test-only тесты, которые явно перечисляют id:
      список всех доступных возможностей, чтение всех information-строк, запись и
      подтверждение чтением наборов comfort/power, case/connections, spatial audio и
      кнопок/цикла режимов. Продукт не менялся.
3. Каждая записанная клетка получила минимум один `test:`/`run:`; ссылки — точные
   имена тестов и точные строки `PASS` закоммиченного лога. `unknown` не получил
   доказательств (это проверяет гейт), `missing`/`exception` не трогались.
4. Доступность на CLI дополнительно сверена запуском собранного `openscl4`:
   `list-settings --json --no-categories` на demo-устройстве `SoundcoreA3954`
   перечисляет ровно те 50 id, которые упомянуты в тестах; `-get` подтверждает
   значения виртуального состояния. Это ручная сверка, в гейт записаны тесты, а не
   сама сверка.

## 3. Что заполнено

Итог: **56 клеток** — 18 на `desktop-pilot` и 38 на `cli`. Все — `verified`.

### 3.1 `desktop-pilot` (18)

| Возможности                                                                                                                                                                                                              | Доказательство                                                                                                                                                                 |
| ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `batteryLevelLeft`, `batteryLevelRight`                                                                                                                                                                                  | `run:docs/evidence/304-app-check-en-checks.txt::PASS the Overview page shows the confirmed batteries` (проверка ждёт 96 % / 98 % / 100 % виртуального A3954)                   |
| `firmwareVersionLeft`, `firmwareVersionRight`                                                                                                                                                                            | `run:docs/evidence/304-app-check-en-checks.txt::PASS the About page shows the confirmed firmware row` (проверка ждёт `04.29 / 04.29 / 01.58`)                                  |
| `customEqualizerProfile`                                                                                                                                                                                                 | `run:…::PASS the page names the edited curve as the user-defined one` + `test:desktop/src/pilot/app_eq.rs::the_visible_curve_is_the_confirmed_one_and_starts_as_a_custom_edit` |
| `leftSinglePress`, `rightSinglePress`, `leftDoublePress`, `rightDoublePress`, `leftTriplePress`, `rightTriplePress`, `leftLongPress`, `rightLongPress`, `leftSlideUp`, `rightSlideUp`, `leftSlideDown`, `rightSlideDown` | `test:desktop/src/pilot/app_wiring.rs::the_a3954_controls_page_lists_every_confirmed_gesture_and_the_reset` (называет все 12 id по сторонам)                                   |
| `resetButtonsToDefault`                                                                                                                                                                                                  | тот же тест + `run:…::PASS the Controls page offers the acknowledged button reset`                                                                                             |

### 3.2 `cli` (38)

| Возможности                                                                                                                                            | Доказательство                                                                                                                                                                                |
| ------------------------------------------------------------------------------------------------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `airPressure`, `twsStatus`, `batteryLevelRight`, `caseBatteryLevel`, `firmwareVersionRight`, `caseFirmwareVersion`                                     | `test:cli/tests/device.rs::virtual_a3954_reads_the_confirmed_information_rows` (точные значения виртуального состояния) + `…::virtual_a3954_lists_the_capabilities_of_every_confirmed_module` |
| `customEqualizerProfile`                                                                                                                               | `test:cli/tests/device.rs::saved_equalizer_profiles_keep_the_legacy_import_export_contract` (пишет и читает профиль) + список                                                                 |
| `leftSinglePress` … `rightSlideDown` (12), `normalModeInCycle`, `transparencyModeInCycle`, `noiseCancelingModeInCycle`                                 | `test:cli/tests/device.rs::a3954_buttons_and_ambient_mode_cycle_write_and_confirm` (каждый id записан и подтверждён свежим чтением; reset — acknowledged) + список                            |
| `limitHighVolume`, `limitHighVolumeDbLimit`, `limitHighVolumeRefreshRate`, `easyChat`, `easyChatWaitTime`, `soundLeakCompensation`, `lowBatteryPrompt` | `test:cli/tests/device.rs::a3954_comfort_and_power_settings_write_and_confirm` + список                                                                                                       |
| `atmospheric`, `remoteCamera`, `findDevice`, `caseSpatialAudio`, `caseLanguage`, `dualConnections`                                                     | `test:cli/tests/device.rs::a3954_case_features_language_and_connections_write_and_confirm` + список                                                                                           |
| `spatialAudioMode`, `spatialAudioMusicMode`                                                                                                            | `test:cli/tests/device.rs::a3954_spatial_audio_writes_and_confirms` + список                                                                                                                  |
| `resetButtonsToDefault`                                                                                                                                | `test:cli/tests/device.rs::a3954_buttons_and_ambient_mode_cycle_write_and_confirm` (действие принято как acknowledged) + список                                                               |

Новые тесты — только доказательство существующего поведения (characterization):
продукт не менялся, гейт не ослаблялся. Все они зелёные на текущем коде.

## 4. Что осталось и почему

На A3954 осталось **11 `unknown`** (6 на пилоте, 5 на CLI) и 1 `missing` на каждой
модульной поверхности:

| Строка                                            | Поверхности            | Причина                                                                                                                                                                                                                                                                                                           |
| ------------------------------------------------- | ---------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `hostDevice`, `isChargingLeft`, `isChargingRight` | `desktop-pilot`, `cli` | Декодер A3954 в `core/crates/models/src/driver.rs` (`decode_a3954_state`) ставит `host_device: None` и `battery_charging: None`: значения не приходят из состояния, каталог не может их показать. Нужна продуктовая работа (декодировать поля) или исключение владельца.                                          |
| `airplaneMode`, `windNoiseSuppression`            | `desktop-pilot`, `cli` | **Обновление #431:** восстановлены в shared-каталоге и shared/Desktop matrix: `airplaneMode` публикуется из `A3954SoundModeControls.airplane_mode` (новая `SetAirplaneMode`), `windNoiseSuppression` — из control-байта через extended sub-mode путь; клетки переведены в `verified`, исключение EXC-012 удалено. |
| `twsStatus`                                       | `desktop-pilot`        | На CLI строка доступна (`state.tws_connected`), но пилотное окно не рисует information-строку TWS: флаг используется только для бейджа «1 earbud». Нужна строка в окне или решение владельца.                                                                                                                     |
| `presetEqualizerProfile`                          | обе                    | Остаётся `missing`: причина уже записана — «No core table exists for `presetEqualizerProfile`». Не менялась.                                                                                                                                                                                                      |

Эти 11 строк **не** превращены в `exception`: owner-approved id для них нет, а
неопределённость по правилам гейта — `unknown`, не исключение.

## 5. Готовность гейта до и после

| Метрика                             | До (база `bbcd022e8`) |   После заполнения A3954 |         Δ |
| ----------------------------------- | --------------------: | -----------------------: | --------: |
| `verified`                          |                  1494 |                     1550 |       +56 |
| `exception`                         |                   126 |                      126 |         0 |
| `missing`                           |                   113 |                      113 |         0 |
| `unknown`                           |                  1670 |                     1614 |       −56 |
| Готовность (`verified`+`exception`) |  1620 / 3403 = 47,6 % | 1676 / 3403 = **49,3 %** | +1,7 п.п. |

По поверхностям:

| Поверхность     | До (verified / unknown) | После (verified / unknown) |
| --------------- | ----------------------: | -------------------------: |
| `desktop-pilot` |               195 / 817 |                  213 / 799 |
| `cli`           |               165 / 853 |                  203 / 815 |

`--check` остаётся **красным** (1727 блокирующих строк вместо 1783): это ожидаемо,
гейт закрывают parity-работа R1–R8/Ф0 по всем 40 моделям, а не один PR по A3954.

## 6. Проверки

```sh
python -m unittest discover -s scripts/tests -v
python scripts/model_parity_surfaces.py --report
python scripts/model_parity_surfaces.py --check   # намеренно красный: 1727 строк
prettier --check docs/*.md
CARGO_TARGET_DIR=... cargo fmt --all --check
CARGO_TARGET_DIR=... cargo test --locked -p openscq30-cli --test device
CARGO_TARGET_DIR=... cargo test --locked -p openscq30-lib -p openscq30-desktop
CARGO_TARGET_DIR=... cargo clippy --locked -p openscq30-lib -p openscq30-desktop -p openscq30-cli --all-targets -- -D warnings
CARGO_TARGET_DIR=... cargo build --locked -p openscq30-desktop --bin openscl4
```

Результаты прогона на этой ветке:

| Команда                                                                                                     | Результат                                                                          |
| ----------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------- |
| `python -m unittest discover -s scripts/tests -v`                                                           | OK, 111 тестов                                                                     |
| `python scripts/model_parity_surfaces.py --report`                                                          | 1550 `verified`, 126 `exception`, 113 `missing`, 1614 `unknown`; готовность 49,3 % |
| `python scripts/model_parity_surfaces.py --check`                                                           | exit 1 — 1727 блокирующих строк, это ожидаемо                                      |
| `prettier --check docs/*.md`                                                                                | OK (на LF-копиях, как в baseline)                                                  |
| `cargo fmt --all --check`                                                                                   | OK                                                                                 |
| `cargo test --locked -p openscq30-cli --test device`                                                        | 36 passed, 0 failed                                                                |
| `cargo test --locked -p openscq30-lib -p openscq30-desktop`                                                 | 863 passed, 0 failed, 2 ignored                                                    |
| `cargo clippy --locked -p openscq30-lib -p openscq30-desktop -p openscq30-cli --all-targets -- -D warnings` | OK, предупреждений нет                                                             |
| `cargo build --locked -p openscq30-desktop --bin openscl4`                                                  | OK                                                                                 |

Новые тесты зелёные на текущем коде: это characterization-тесты существующего
поведения, продукт не менялся.

## 7. Что требует продукта или владельца

- `hostDevice`, `isChargingLeft`, `isChargingRight` — декодировать поля A3954 или
  принять исключение владельца.
- `airplaneMode`, `windNoiseSuppression` — восстановлены в #431; см. обновлённую
  матрицу `desktop-pilot`/`cli` выше.
- `twsStatus` на `desktop-pilot` — information-строка в окне пилота или решение
  владельца, что бейджа «1 earbud» достаточно.
- `presetEqualizerProfile` — core-таблица пресетов (как и было в отчёте гейта).

## 8. Ссылки

- [Гейт паритета](dedup-parity-gate.md) · [Матрица `model-parity-surfaces.json`](model-parity-surfaces.json)
- [Исключения](model-parity-exceptions.md) · [Входная матрица](model-parity-1.2.json)
- [UIA-прогон 304](evidence/304-app-check-en-checks.txt)
- [Baseline дедупликации](dedup-baseline.md)
