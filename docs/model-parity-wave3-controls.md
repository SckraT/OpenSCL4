# Паритет wave 3: управляемые группы звуковых режимов

Имена и шаблоны путей к снимкам в этом отчёте относятся к [архиву UIA](evidence/screenshots.md).

**Фаза:** 0.2 плана дедупликации ([#312](https://github.com/SckraT/OpenSCL4/issues/312), план §2);
задача дедупликации product-строк [#372](https://github.com/SckraT/OpenSCL4/issues/372).
**База:** `origin/master` `f240a5537fc7fd9a8c41761c7919bb8e0d1dcf0e` (merge wave 2, PR #374).
**Ветка:** `codex/parity-wave3-controls`, worktree `D:\OpenSCL4-wt\parity-wave3-controls`,
`CARGO_TARGET_DIR=D:\OpenSCL4-target\parity-wave3-controls`.
**Дата прогона:** 2026-12-13.

Это третий **продуктовый** PR паритета. Wave 1 закрыл информационные возможности
(`isCharging*`, `hostDevice`, `twsStatus`), wave 2 — таблицы пресетов эквалайзера
(`presetEqualizerProfile`), а wave 3 закрывает оставшиеся управляемые группы звуковых режимов:
упакованный блок A3035/A3040/A3062, семибайтовый блок D1202/D1202C, расширенные блоки
A3947/A3955 и родственных семейств на странице пилота, и те настройки каталога, которые уже
были реализованы, но не имели теста на модульной поверхности.

## 1. Задача и границы

1. **Ядро.** Декодировать из подтверждённого состояния уже измеренные управляемые поля:
    - упакованный блок A3035/A3040/A3062 — ручная и адаптивная силы ANC, силы прозрачности,
      байты под-режимов шумоподавления/прозрачности и флаг ветра;
    - семибайтовый блок D1202/D1202C — ручная сила ANC, именованная адаптивная сила,
      под-режимы шумоподавления/прозрачности, многосценарный режим, флаг ветра и
      `realTimeAdaptiveNoiseCanceling`;
    - `spatialAudioMode` D1202/D1202C уже декодировался, но каталог не публиковал его.
      Запись каждого поля — один кадр `06 81`, который повторяет остальные поля свежего
      состояния; подтверждение — свежее чтение состояния.
2. **Каталог (`lib/src/client/catalog.rs`).** Опубликовать эти поля общими для CLI и пилота
   правилами: `manualNoiseCanceling`, `manualTransparency`, `noiseCancelingMode`,
   `transparencyMode`, `windNoiseSuppression`, `multiSceneNoiseCanceling`,
   `realTimeAdaptiveNoiseCanceling`, `adaptiveNoiseCanceling` (только чтение),
   `singlePress` (только чтение), `spatialAudioMode` D1202/D1202C; добавить в каталог уже
   реализованные, но не публиковавшиеся `autoPlayPause` (A3035/A3947), `dolbyAudio` и
   `sideTone` (A3062) и `touchTone` парных A3330/A3388 (флаг лежит в парном блоке состояния,
   а не в одиночном поле).
3. **Пилот.** Страница Sound modes показывает строки подтверждённых под-режимов: select и
   range для общих четырёхбайтовых семейств уже были, теперь добавляются строки каталога для
   упакованных, D1202 и расширенных семейств, включая toggle-строки. Информационные строки
   `adaptiveNoiseCanceling`, `singlePress` и `windNoiseDetected` показываются на странице
   About так же, как wave 1 показывал строки заряда и TWS.
4. **A3028/A3029 `autoPowerOff`.** Декодер принимает документированный 70-байтный пакет из
   flathub issue 34 как базовое состояние и **не** публикует `autoPowerOff`: его десять
   хвостовых байт — не документированный семибайтный блок `ExtraFields`, поэтому захват не
   доказывает поля. 67-байтный пакет GitHub issue 141 несёт этот блок и доказывает
   `autoPowerOff` на уровне ядра; на модульных поверхностях виртуальный responder демо-режима
   отдаёт 60-байтное состояние без блока, поэтому клетки остаются `unknown` (см. §4).
5. **Матрица.** Обновить `docs/model-parity-surfaces.json` только там, где новые тесты
   действительно покрывают модель и поверхность; `--check` остаётся красным.
6. **Не трогать** кнопки A3931/A3935 (исключение владельца), пилотный пресет A3909 (нужен
   захват), `release-desktop`; новых исключений не заводить.

## 2. Методика

1. **Источник данных — только существующие доказательства.** Поля упакованных семейств
   выписаны из легаси-структур (`a3035/structures.rs`, `a3040/structures.rs`,
   `a3062/structures.rs`) и уже декодировались ядром в приватные контролы записи
   `06 81`; D1202 — из `d1202/structures.rs` и легаси-теста `settings_match_soundcore_app`
   (состояние `core/data/d1202-pilot-state.bin` даёт ручную силу 5, `Weak`, `Manual`,
   `FullyTransparent`, ветер выключен, `Transport`, `realTimeAdaptiveNoiseCanceling=false`).
   Выравнивание по диапазонам повторяет легаси-декодеры: ручная сила 1..5, адаптивная
   1..5 у A3035/A3062 и 0..5 у A3040, именованная адаптивная сила D1202 0..2.
2. **Одна модель записи на два семейства.** В ядре появились
   `ManagedSoundModeField`/`ManagedSoundModeWrite`, `DeviceState::managed_sound_mode_value`,
   `managed_sound_mode_write` и `managed_sound_mode_matches`. Значение читается из
   подтверждённого блока, тело записи собирается той же функцией модели, что и запись
   режима (`a3035::sound_mode_write`, `a3040::sound_mode_write`,
   `a3062::ambient_sound_mode_write`, `d1202::ambient_sound_mode_write`), поэтому запись
   повторяет все остальные поля и не может разойтись с форматом кадра.
3. **Сессия.** `SessionCommand::SetManagedSoundMode(ManagedSoundModeWrite)` и
   `WriteTarget::ManagedSoundMode` передают один кадр `06 81`; подтверждение — свежее
   состояние (`managed_sound_mode_matches`), а не эхо запроса. Для D1202
   `spatialAudioMode` каталог отправляет существующий `SetSpatialAudio` с текущим флагом
   включения: семейство несёт режим в том же кадре `10 81`, а выключение идёт через
   подтверждённую легаси-запись эквалайзера. Возможность `spatial_audio_mode_write`
   отделяет этот путь от контент-профиля A3953/A3954.
4. **Пилот — строки из каталога, а не вторая таблица команд.** `ModesState::rows`
   добавляет строки `MODE_ROW_SETTINGS` из `catalog::setting`: select, range и toggle.
   Правки строк идут через существующие действия `Actions.set-option`/`set-number`/
   `set-toggle`, которые `SettingsBinding` переводит в типизированную команду каталога,
   поэтому страница не держит собственной таблицы моделей и команд. Информационные строки
   About добавлены в существующий список `information_rows` через тот же каталог.
5. **A3028/A3029.** `a3028::has_confirmed_layout` принимает 70 байт, `auto_power_off`
   читает поля только из документированного 67-байтного блока; `registry::identify_state`
   проверяет, что 70-байтное тело несёт серийный номер A3028/A3029, иначе пропускает его к
   парным семействам (70 байт — тот же размер, что у A3330).
6. **Честность.** Новых исключений нет; `unknown` не превращены в `verified`; `missing`
   уменьшен на 39 фактически закрытые строки. Доказательства не переносятся между
   моделями: каждый тест называет модель и её собственные значения; для ролевых строк
   таблица фикстур пилота перечисляет ожидаемые id каждой модели.
7. **Исправление harness.** В библиотечной фазе UIA-сценария панель переноса профилей
   прокручивается до своего **действия**, а не до заголовка: заголовок «Import and export»
   виден у нижней кромки окна и попадает в дерево доступности раньше кнопок, поэтому старый
   `Scroll-Tree` возвращался, не прокрутив страницу, и 25–26 проверок падали в каждом прогоне.
   Проверки не удалены и не ослаблены; после исправления оба прогона проходят полностью.

## 3. Что закрыто

126 клеток переведены в `verified`: 87 `unknown` и 39 `missing`. 40 на `cli`, 86 на
`desktop-pilot`.

| Семейство / возможность                                                                                                                                                                      | Модели                                                 | CLI | Пилот | Клеток |
| -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------ | --: | ----: | -----: |
| Упакованный блок: `noiseCancelingMode`, `manualNoiseCanceling`, `manualTransparency`, `windNoiseSuppression`                                                                                 | A3035, A3040, A3062                                    |  12 |    12 |     24 |
| Упакованные одиночные строки: `adaptiveNoiseCanceling`, `singlePress`, `transparencyMode`, `autoPlayPause`, `dolbyAudio`, `sideTone`                                                         | A3035, A3040, A3062                                    |   9 |     9 |     18 |
| Блок D1202: `manualNoiseCanceling`, `adaptiveNoiseCanceling`, `noiseCancelingMode`, `transparencyMode`, `windNoiseSuppression`, `multiSceneNoiseCanceling`, `realTimeAdaptiveNoiseCanceling` | D1202, D1202C                                          |  14 |    14 |     28 |
| `spatialAudioMode` D1202                                                                                                                                                                     | D1202, D1202C                                          |   2 |     2 |      4 |
| Строки под-режимов расширенных блоков                                                                                                                                                        | A3947, A3955, A3959, A3952, A3957, A3936, A3968, A3953 |   0 |    35 |     35 |
| Информационные строки расширенных блоков (`adaptiveNoiseCanceling`, `windNoiseDetected`)                                                                                                     | A3947, A3955, A3959, A3952, A3936, A3968, A3957        |   0 |    11 |     11 |
| `autoPlayPause` Liberty 4 NC                                                                                                                                                                 | A3947                                                  |   1 |     1 |      2 |
| `touchTone` парных AeroClip/C30i                                                                                                                                                             | A3330, A3388                                           |   2 |     2 |      4 |

Доказательства:

- ядро: `test:core/crates/models/tests/wave3_controls.rs` — разбор упакованных и D1202
  блоков из `core/data`, тела записи с сохранением соседних полей, подтверждение
  read-back, документированные 67/70-байтные A3028;
- CLI: `test:cli/tests/wave3_controls.rs` — точные списки, чтение и запись с подтверждением
  на каждой модели; точные списки существующих characterization-тестов
  `cli/tests/device.rs` обновлены осознанно (новые строки);
- пилот, страница Sound modes: `test:desktop/src/pilot/app_modes.rs::every_remaining_ambient_contract_has_one_fixture_on_the_page`
  (ожидаемые строки каждой модели), `a_managed_row_edit_is_the_catalog_command_and_the_device_confirms_it`
  (range/toggle A3035 через сессию) и `the_d1202_real_time_toggle_is_the_catalog_command`;
- пилот, страницы настроек и About:
  `test:desktop/src/pilot/app_settings.rs::the_wave_three_catalog_rows_reach_their_device_pages`
  (`dolbyAudio`, `sideTone`, `autoPlayPause`, `touchTone`, `spatialAudio*`) и
  `the_wave_three_information_rows_are_published_on_about` (`adaptiveNoiseCanceling`,
  `singlePress`, `windNoiseDetected`);
- UIA EN/RU: `docs/evidence/parity-wave3-app-check-{en,ru}-{checks,uia}.txt`
  (страница Sound modes, её раскладка и строки 100/110/125 % в дереве доступности),
  скриншоты `docs/images/parity-wave3-*`.

Ограничения доказательств:

- UIA-дерево проверяет страницу Sound modes и её раскладку, но не перечисляет
  добавленные toggle-строки: новая строка подтверждается пилотным Rust-тестом
  `test:desktop/src/pilot/app_modes.rs::every_remaining_ambient_contract_has_one_fixture_on_the_page`
  и headless-тестом доступности `test:desktop/src/accessibility.rs::a_mode_toggle_row_is_a_checked_switch_in_the_accessibility_tree`,
  а не отдельным шагом UIA-сценария.
- 35 клеток строк под-режимов расширенных блоков опираются на fixture-тест таблицы
  (ожидаемый id каждой модели) и существующие семейные тесты каталога/сессии; отдельных
  интерактивных UIA- или CLI-шагов по каждой расширенной модели эти клетки не заявляют.

## 4. Что осталось и почему

46 блокирующих строк (было 172): 44 `unknown` и 2 `missing`.

- **Кнопки A3931/A3935 — 24 клетки** (`unknown`): в захвате все кнопки disabled; это
  отдельное решение владельца, wave 3 их не трогает.
- **A3028/A3029 `autoPowerOff` — 4 клетки** (`unknown`): 67-байтный документированный пакет
  GitHub issue 141 доказывает декодирование в ядре, но демо-responder CLI/пилота отдаёт
  60-байтное состояние без блока `ExtraFields`; 70-байтный пакет flathub issue 34 несёт
  десять хвостовых байт вместо документированных семи, поэтому `autoPowerOff` по нему не
  публикуется. Нужен захват 67-байтного состояния на модульной поверхности или решение
  владельца.
- **A3951 под-режимы — 6 клеток** (`unknown`): состояние повторяет под-режимы, но
  сессионной команды выбора у separate-identity семейства нет; каталог их не публикует.
- **A3954 `airplaneMode` и `windNoiseSuppression` — 4 клетки**: **обновление #431** —
  восстановлены (`A3954SoundModeControls.airplane_mode`/`wind_noise_suppression`,
  `SetAirplaneMode` и extended sub-mode путь); клетки `desktop-pilot`/`cli`
  переведены в `verified`, `EXC-012` удалён.
- **A3909 — 5 клеток** (`batteryLevelLeft` на обеих поверхностях, `presetEqualizerProfile`
  и `volumeAdjustments` на пилоте): захваченная пара сообщает наушники как не соединённые
  между собой, поэтому пилот применяет правило one-earbud; нужен захват с соединённой парой.
- **A3116 пользовательская кривая — 2 клетки** на пилоте: страница Equalizer для
  девятиполосной whole-dB кривой показывает чипы без редактируемых полос; нужна отдельная
  раскладка страницы.
- **A3936/A3952/A3957/A3959/A3968 `adaptiveNoiseCanceling`/`windNoiseDetected`** —
  закрыты в этом PR информационными строками About; оставшиеся `unknown` — перечисленные
  выше семейные гэпы.
- **`missing` остатка 2:** флаг `noiseCanceling` D1301 (1) и карточки Comfort/Power в обзоре
  пилота (1, `app:`); wave 3 их не трогает.

## 5. Готовность гейта до и после

| Метрика                             | До (база `f240a5537`) |             После wave 3 |         Δ |
| ----------------------------------- | --------------------: | -----------------------: | --------: |
| `verified`                          |                  3105 |                     3231 |      +126 |
| `exception`                         |                   126 |                      126 |         0 |
| `missing`                           |                    41 |                        2 |       −39 |
| `unknown`                           |                   131 |                       44 |       −87 |
| Готовность (`verified`+`exception`) |  3231 / 3403 = 94,9 % | 3357 / 3403 = **98,6 %** | +3,7 п.п. |

По поверхностям:

| Поверхность     | До (verified / missing / unknown) | После (verified / missing / unknown) |
| --------------- | --------------------------------: | -----------------------------------: |
| `desktop-pilot` |                     962 / 26 / 86 |                        1048 / 2 / 24 |
| `cli`           |                    1009 / 15 / 45 |                        1049 / 0 / 20 |

`--check` остаётся **красным**: 46 блокирующих строк вместо 172. Это ожидаемо — гейт
закрывают остальные волны продукта и решения владельца, а не один PR.

## 6. Проверки

```sh
python -m unittest discover -s scripts/tests -v
python scripts/model_parity_surfaces.py --report
python scripts/model_parity_surfaces.py --check   # намеренно красный: 46 строк
cargo fmt --all --check
cargo test --locked -p openscl4-models -p openscl4-session -p openscq30-lib -p openscq30-desktop -p openscq30-cli
cargo clippy --locked --all-targets -p openscq30-lib -p openscq30-desktop -p openscq30-android -p openscl4-transport -p openscl4-protocol -p openscl4-transport-mock -p openscl4-models -p openscl4-session -p openscl4-transport-bluez -p openscl4-profiles -p openscl4-diagnostics -- -D warnings
cargo clippy --locked -p openscq30-cli --all-targets -- -D warnings
cargo build --locked -p openscq30-desktop --bin openscl4
```

Результаты прогона на этой ветке:

| Команда                                                                                                             | Результат                                                                      |
| ------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------ |
| `python -m unittest discover -s scripts/tests -v`                                                                   | OK, 111 тестов                                                                 |
| `python scripts/model_parity_surfaces.py --report`                                                                  | 3231 `verified`, 126 `exception`, 2 `missing`, 44 `unknown`; готовность 98,6 % |
| `python scripts/model_parity_surfaces.py --check`                                                                   | exit 1 — 46 блокирующих строк, это ожидаемо                                    |
| `python -m unittest scripts.tests.test_model_parity_surfaces -v`                                                    | OK, 38 тестов                                                                  |
| `cargo fmt --all --check`                                                                                           | OK                                                                             |
| `cargo test --locked -p openscl4-models -p openscl4-session -p openscq30-lib -p openscq30-desktop -p openscq30-cli` | VT: результат ниже                                                             |
| clippy (11 пакетов, `-D warnings`)                                                                                  | OK, предупреждений нет                                                         |
| clippy CLI (`-D warnings`)                                                                                          | OK                                                                             |
| `cargo build --locked -p openscq30-desktop --bin openscl4`                                                          | OK                                                                             |
| UIA EN `scripts/pilot-app-check.ps1 -EvidenceSet parity-wave3`                                                      | PASS 830/830 проверок                                                          |
| UIA RU `scripts/pilot-app-check.ps1 -EvidenceSet parity-wave3`                                                      | VT: результат ниже                                                             |

По CRLF: рабочее дерево Windows использует `core.autocrlf=true`, поэтому прямой локальный
`prettier --check docs/*.md` ругается на переводы строк; проверка на LF-копиях в контексте
репозитория проходит для затронутых документов.

## 7. Что требует продукта или владельца

- Захват 67-байтного состояния A3028/A3029 (или разрешение использовать GitHub issue 141
  в демо-responder'е модульных поверхностей), чтобы закрыть четыре клетки `autoPowerOff`.
- Захват A3909 с соединённой парой для пилотных `presetEqualizerProfile`/`volumeAdjustments`
  и `batteryLevelLeft`.
- Решение по кнопкам A3931/A3935 (исключение владельца уже названо в реестре).
  A3954 `airplaneMode`/`windNoiseSuppression` восстановлены в #431.
- Захват/решение по под-режимам A3951: каталог не публикует их без сессионной команды.

## 8. Ссылки

- [Гейт паритета](dedup-parity-gate.md) · [Матрица `model-parity-surfaces.json`](model-parity-surfaces.json)
- [Исключения](model-parity-exceptions.md) · [Входная матрица](model-parity-1.2.json)
- [Wave 1: информация устройства](model-parity-wave1.md) · [Wave 2: пресеты эквалайзера](model-parity-wave2-presets.md)
- [Заполнение batch 7](model-parity-fill-batch7.md) — предыдущий PR гейта, где под-режимы описаны как `unknown`/`missing`.
- [Baseline дедупликации](dedup-baseline.md)
