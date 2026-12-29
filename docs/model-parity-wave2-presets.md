# Паритет wave 2: пресеты эквалайзера из таблиц легаси-регистраций

**Фаза:** 0.2 плана дедупликации ([#312](https://github.com/SckraT/OpenSCL4/issues/312), план §2);
задача дедупликации product-строк [#372](https://github.com/SckraT/OpenSCL4/issues/372).
**База:** `origin/master` `511e0094ffa3a03ff282f7b62545c699446eed15` (merge wave 1, PR #373).
**Ветка:** `codex/parity-wave2-presets`, worktree `D:\OpenSCL4-wt\parity-wave2-presets`,
`CARGO_TARGET_DIR=D:\OpenSCL4-target\parity-wave2-presets`.
**Дата прогона:** 2026-12-13.

Это второй **продуктовый** PR паритета: wave 1 закрыл информационные возможности
(`isCharging*`, `hostDevice`, `twsStatus`), а wave 2 закрывает единственную оставшуюся строку,
у которой не было core-таблицы, — `presetEqualizerProfile`. У 36 моделей на обеих модульных
поверхностях она стояла `missing` с причиной «No core table exists for `presetEqualizerProfile`».
Таблицы пресетов уже существуют в легаси-регистрациях (`lib/src/devices/soundcore/**`); этот PR
переносит их в модульное ядро, подключает общий каталог и доказывает паритет тестами, не меняя
протокол и запись.

## 1. Задача и границы

1. **Ядро.** Перенести в `core/crates/models` таблицы фабричных пресетов всех моделей, у которых
   легаси-регистрация их называет, **из существующих легаси-таблиц** (не угадывая): общая
   двадцатидвухэлементная таблица и её вариант type 2, собственные таблицы моделей, таблицы
   шести моделей со своими модулями и таблица A3909 (имена в легаси-модуле те же общие, кривые — восемь полос в целых дБ). A3116 и A3949 уже
   были в ядре — их таблицы не меняются.
2. **Каталог и клиенты.** `presetEqualizerProfile` в общем каталоге (`lib/src/client/catalog.rs`)
   для desktop-пилота и CLI: имена, ids, 22/6/22 пресета, имена A3909 — из общей легаси-таблицы
   имён. Общая клиентская правило `lib/src/client/equalizer.rs::factory_presets` читает таблицы
   ядра, чтобы страница пилота и CLI-контракт не могли разойтись. Протокол и формат записи не
   меняются: запись — тот же `ApplyQuickPreset`, что и раньше.
3. **Тесты.** Пер-семейные тесты ядра, тест паритета ядра с легаси-регистрациями (доказательство
   происхождения данных), CLI-характеризация на всех 39 моделях с таблицами, пилот-тест
   доступности/чипов на 36 моделях, осознанное обновление точных списков `cli/tests/device.rs`.
4. **Матрица.** Обновить `docs/model-parity-surfaces.json` только там, где новые тесты
   действительно покрывают модель и поверхность; `missing` уменьшается на фактическое число.
5. **Не трогать** A3931/A3935 buttons, A3028/A3029 autoPowerOff, реестр исключений и строки
   других моделей; `release-desktop` не менялся.

## 2. Методика

1. **Источник данных.** Таблицы выписаны из легаси-модулей дословно:
    - `lib/src/devices/soundcore/common/modules/equalizer.rs` — `common_settings()` (22 пресета,
      ids `0`–`21`) и `common_settings_type_2()` (22 пресета; отличается кривой `Rock` в полосах
      6/7). Первая таблица — A3004, A3027/A3030, A3028/A3029, A3031, A3033, A3926, A3930,
      A3931/A3935, A3933/A3939, A3945, A3951; вторая — A3388, A3936, A3947, A3948, A3953, A3954,
      A3955, A3957, A3959, A3968, D1202/D1202C и (как база регистрации) A3949.
    - собственные таблицы: `a3005.rs` (22 записи: общая таблица без стандартного `BassBooster` id 2
      плюс `BassBooster` id `0x7e7e` в конце; её же дословно повторяют `a3035` и `a3062`),
      `a3040` (21 запись, без `BassBooster` вовсе), `a3330` (один пресет), `a3876` (свои `Balanced`,
      `SpokenWord`/`Podcast`, `VolumeBooster`), `a3944`, `a3952`, `d1101` (шесть записей).
    - A3909: `a3909/modules/equalizer.rs` — 22 идентификатора с восемью полосами в целых дБ;
      имена берутся из общей таблицы имён (см. п. 3).
    - A3116 и A3949 уже жили в ядре (`a3116::PRESETS`, `a3949::PRESETS`) и остались как есть.
      Новый модуль `core/crates/models/src/presets.rs` держит общий тип `FactoryPreset` (id, имя,
      десятиполосная кривая в десятых дБ), таблицы и `factory_presets(model) -> Option<&'static
[FactoryPreset]>`; `D1301` — `None` (её регистрация таблицы не называет, и в матрице строки нет).
2. **Доказательство происхождения.** Перед отвязкой от прежних драйверов (#523)
   [проверка регистраций на f058b716e](https://github.com/SckraT/OpenSCL4/blob/f058b716efb30bb132d1306fc4c917aa90b4d1bd/lib/src/client/equalizer.rs#L660-L884)
   сверила порядок, идентификаторы, имена и полосы 13 таблиц с данными
   [эталона EQ](../lib/src/client/fixtures/equalizer_reference.json) из #486. Расхождений нет.
   Таблицы охватывают 39 моделей, у D1301 заводских пресетов нет. A3949 использует
   commonType2 без пользовательской кривой. Для A3909 значения в целых дБ пересчитаны
   в десятые, для A3116 девять полос дополнены нулевой десятой.
   Тест `client::equalizer::tests::the_core_factory_tables_are_the_legacy_registrations`
   сверяет таблицы ядра с этим фиксированным эталоном без вызова прежних драйверов.
   Аналогично [эталон звуковых режимов](../lib/src/client/fixtures/sound_mode_reference.json)
   фиксирует 11 позиций шкалы клиента и подписи подрежимов. На той же ревизии сверены
   переводы четырёх подрежимов шумоподавления и двух подрежимов прозрачности.
   Оба файла содержат ссылки на исходники и фиксируют клиентские правила без аппаратных измерений.
3. **Имена A3909.** Константа 22 легаси-имён переехала в ядро (`LEGACY_PRESET_NAMES`), а таблица
   A3909 в ядре теперь называет пресеты этими именами: каталог больше не держит собственный
   fallback `PRESET_NAMES` + `a3909_preset_setting`, а берёт общую таблицу ядра, как и пилот.
4. **Клиентское правило.** `factory_presets(model)` в `lib/src/client/equalizer.rs` теперь читает
   `openscl4_models::factory_presets(model)` для всех моделей. Для моделей с восемью хранимыми
   полосами (семейство A3027/A3028/A3029/A3030/A3031/A3033, A3909/A3926/A3930/A3951,
   A3931/A3935 и A3953/A3957) клиентское правило обнуляет невидимые полосы за пределами
   раскладки: ядро само отказывает кривой с ненулевой полосой за пределами хранимой раскладки
   (`equalizer_is_writable`), а легаси-окно эти полосы не отправляло. Так запись пресета проходит
   проверку ядра и подтверждается свежим чтением. Слова для `Balanced` и `VolumeBooster` добавлены
   в карту подписей из легаси-таблиц `a3876`/`d1101`.
5. **Каталог.** `preset_table(model)` в `lib/src/client/catalog.rs` — теперь только общее правило;
   `presetEqualizerProfile` перечисляет 39 моделей с таблицами, у A3116/A3949/A3909 прежние
   значения и evidence не менялись. Строка появляется, когда подтверждённое состояние несёт
   кривую (как и раньше), и пишется тем же `ApplyQuickPreset`.
6. **Тесты.**
    - Ядро: `core/crates/models/tests/wave2_presets.rs` — пер-семейные таблицы: общая и type 2
      (порядок/ids/22 записи и различие `Rock`), семейство Q11i (`0x7e7e`), Space A40 (21),
      C30i (1), A3876/A3944/A3952/D1101, A3116/A3949 без изменений, A3909 с общими именами,
      диапазон полос, отсутствие таблицы у D1301.
    - CLI: `cli/tests/device.rs::the_legacy_factory_preset_tables_are_listed_and_applied_for_every_registered_model`
      — на каждой из 36 моделей точный список опций семейства, чтение текущего значения (имя своей
      таблицы или `null`), запись пресета и подтверждение чтением; у A3936/A3952/A3968 виртуальный
      responder не применяет кривую, поэтому тест фиксирует типизированный `unconfirmed` с
      `requested EqualizerSetting` вместо выдуманного `applied`. Плюс
      `the_q11i_family_writes_its_own_bass_booster_identifier` — `BassBooster` с id `0x7e7e`
      проходит через общий каталог на всех трёх моделях семейства.
    - Пилот: `desktop/src/pilot/app_eq.rs::the_wave_two_factory_tables_fill_the_equalizer_page_of_every_family`
      — на 36 моделях страница Equalizer доступна, показывает подтверждённый пресет и чипы таблицы
      в порядке таблицы, подписи — слова окна, свёрнутый срез — правило `SHOWN_PRESETS`, развёрнутый
      — вся таблица. A3909 в цикл не входит: захваченная пара сообщает наушники как не соединённые
      между собой, поэтому страница применяет правило one-earbud (имена уже в ядре и подтверждены
      CLI-тестом; для пилота нужен захват с соединённой парой).
    - Точные списки `cli/tests/device.rs` обновлены осознанно: в каждый ожидаемый набор,
      который перечисляет настройки модели, добавлена ровно одна строка `presetEqualizerProfile`
      (только в наборы, которые его раньше не содержали); наборы аргументов `--get`/`--set` не
      затронуты.
7. **Честность.** Новых исключений нет; `unknown` не превращены в `verified`; `missing` уменьшен
   на 72 фактически закрытые строки. Доказательства не переносятся между моделями: CLI-тест
   называет каждую модель и её собственный набор опций/значение, пилот-тест — каждую пару и её
   подтверждённое состояние. Запись подтверждена на 33 моделях; на трёх responder кривую не
   применяет — там зафиксирован типизированный отказ, и это не выдаётся за подтверждённую запись.

## 3. Что закрыто

72 клетки (36 моделей × 2 поверхности) переведены из `missing` в `verified`.

| Возможность              | Модели                                                                                                                                                                                                                                                      | Поверхности | Клеток |
| ------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------- | -----: |
| `presetEqualizerProfile` | A3004, A3005, A3027, A3028, A3029, A3030, A3031, A3033, A3035, A3040, A3062, A3330, A3388, A3876, A3926, A3930, A3931, A3933, A3935, A3936, A3939, A3944, A3945, A3947, A3948, A3951, A3952, A3953, A3954, A3955, A3957, A3959, A3968, D1101, D1202, D1202C | pilot, cli  |     72 |

Доказательства: `test:cli/tests/device.rs::the_legacy_factory_preset_tables_are_listed_and_applied_for_every_registered_model`
и `test:desktop/src/pilot/app_eq.rs::the_wave_two_factory_tables_fill_the_equalizer_page_of_every_family`
на модульных поверхностях; `test:lib/src/client/equalizer.rs::the_core_factory_tables_are_the_legacy_registrations`
и `test:openscl4-models::wave2_presets` — происхождение и пер-семейные таблицы. A3116, A3949 и
A3909 сохраняют прежние клетки: у A3909 CLI был `verified`, пилот остаётся `unknown`.

## 4. Что осталось и почему

- **A3909 на пилоте** — `unknown`, не `missing`: имена пресетов теперь в ядре (общая легаси-таблица
  имён), CLI-контракт подтверждает и список, и запись; страница пилота не рисуется, потому что
  захваченная пара A3909 сообщает `twsStatus: Disconnected` и срабатывает правило one-earbud.
  Нужен захват с соединённой парой (или решение владельца); в `missing` эта клетка не входит.
- **D1301** — таблицы нет и строки `presetEqualizerProfile` в матрице нет; регистрация Sleep A30
  таблицу не называет.
- **`missing` остатка 41** (было 113): 37 — суб-поля режимов, не декодированные как настройки
  (A3035/A3040/A3062, A3951, D1202/D1202C, A3947/A3955 на пилоте), 2 — расширенные суб-режимы без
  строк на странице пилота (A3959/A3947/A3955-семейства), 1 — флаг `noiseCanceling` D1301, 1 —
  карточки Comfort/Power в обзоре пилота. Wave 2 их не трогает.
- **Ошибочные/блокирующие клетки не подделывались:** `--check` по-прежнему красный на 172 строках
  (131 `unknown` + 41 `missing`) вместо 244; закрытие — работа следующих волн паритета.

## 5. Готовность гейта до и после

| Метрика                             | До (база `511e0094f`) |             После wave 2 |         Δ |
| ----------------------------------- | --------------------: | -----------------------: | --------: |
| `verified`                          |                  3033 |                     3105 |       +72 |
| `exception`                         |                   126 |                      126 |         0 |
| `missing`                           |                   113 |                       41 |       −72 |
| `unknown`                           |                   131 |                      131 |         0 |
| Готовность (`verified`+`exception`) |  3159 / 3403 = 92,8 % | 3231 / 3403 = **94,9 %** | +2,1 п.п. |

По поверхностям:

| Поверхность     | До (verified / missing / unknown) | После (verified / missing / unknown) |
| --------------- | --------------------------------: | -----------------------------------: |
| `desktop-pilot` |                     926 / 62 / 86 |                        962 / 26 / 86 |
| `cli`           |                     973 / 51 / 45 |                       1009 / 15 / 45 |

`--check` остаётся **красным**: 172 блокирующие строки вместо 244. Это ожидаемо — гейт закрывают
остальные волны продукта, а не один PR.

## 6. Проверки

```sh
python -m unittest discover -s scripts/tests -v
python scripts/model_parity_surfaces.py --report
python scripts/model_parity_surfaces.py --check   # намеренно красный: 172 строки
cargo fmt --all --check
cargo test --locked -p openscl4-models -p openscl4-session -p openscq30-lib -p openscq30-desktop -p openscq30-cli
cargo clippy --locked --all-targets -p openscq30-lib -p openscq30-desktop -p openscq30-android -p openscl4-transport -p openscl4-protocol -p openscl4-transport-mock -p openscl4-models -p openscl4-session -p openscl4-transport-bluez -p openscl4-profiles -p openscl4-diagnostics -- -D warnings
cargo clippy --locked -p openscq30-cli --all-targets -- -D warnings
cargo build --locked -p openscq30-desktop --bin openscl4
```

Результаты прогона на этой ветке:

| Команда                                                                                                                                                                                                                                                                                               | Результат                                                                        |
| ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------- |
| `python -m unittest discover -s scripts/tests -v`                                                                                                                                                                                                                                                     | OK, 111 тестов                                                                   |
| `python scripts/model_parity_surfaces.py --report`                                                                                                                                                                                                                                                    | 3105 `verified`, 126 `exception`, 41 `missing`, 131 `unknown`; готовность 94,9 % |
| `python scripts/model_parity_surfaces.py --check`                                                                                                                                                                                                                                                     | exit 1 — 172 блокирующие строки, это ожидаемо                                    |
| `prettier --check docs/*.md`                                                                                                                                                                                                                                                                          | OK на LF-копиях в контексте репозитория (`.editorconfig` + LF)                   |
| `cargo fmt --all --check`                                                                                                                                                                                                                                                                             | OK                                                                               |
| `cargo test --locked -p openscl4-models -p openscl4-session -p openscq30-lib -p openscq30-desktop -p openscq30-cli`                                                                                                                                                                                   | 2518 passed, 0 failed (95 тестовых бинарников)                                   |
| `cargo clippy --locked --all-targets -p openscq30-lib -p openscq30-desktop -p openscq30-android -p openscl4-transport -p openscl4-protocol -p openscl4-transport-mock -p openscl4-models -p openscl4-session -p openscl4-transport-bluez -p openscl4-profiles -p openscl4-diagnostics -- -D warnings` | OK, предупреждений нет                                                           |
| `cargo clippy --locked -p openscq30-cli --all-targets -- -D warnings`                                                                                                                                                                                                                                 | OK, предупреждений нет                                                           |
| `cargo build --locked -p openscq30-desktop --bin openscl4`                                                                                                                                                                                                                                            | OK                                                                               |

Отдельные прогоны новых доказательств:

| Команда                                                                                                                                    | Результат                                     |
| ------------------------------------------------------------------------------------------------------------------------------------------ | --------------------------------------------- |
| `cargo test --locked -p openscl4-models --test wave2_presets`                                                                              | 8 passed, 0 failed                            |
| `cargo test --locked -p openscq30-lib --lib client::equalizer`                                                                             | 17 passed, 0 failed                           |
| `cargo test --locked -p openscq30-cli --test device preset`                                                                                | 3 passed, 0 failed (в т.ч. 36-модельный тест) |
| `cargo test --locked -p openscq30-desktop --lib pilot::app_eq::tests::the_wave_two_factory_tables_fill_the_equalizer_page_of_every_family` | 1 passed, 0 failed                            |

По CRLF: рабочее дерево Windows использует `core.autocrlf=true`, поэтому прямой локальный
`prettier --check docs/*.md` ругается на переводы строк во всех файлах; проверка на LF-копиях в
контексте репозитория (рядом лежит `.editorconfig`) проходит для всех четырёх затронутых
документов, включая новый.

## 7. Что требует продукта или владельца

- Захват A3909 с соединённой парой или решение владельца, что CLI-поверхности достаточно, для
  одной клетки `presetEqualizerProfile` на пилоте.
- Оставшиеся `missing`/`unknown` — прежние продуктовые гэпы (суб-поля Sound modes, карточки
  Comfort/Power, флаг D1301, A3028/A3029 `autoPowerOff`, кнопки A3931/A3935); wave 2 их не трогает.

## 8. Ссылки

- [Гейт паритета](dedup-parity-gate.md) · [Матрица `model-parity-surfaces.json`](model-parity-surfaces.json)
- [Исключения](model-parity-exceptions.md) · [Входная матрица](model-parity-1.2.json)
- [Wave 1: информация устройства](model-parity-wave1.md) — предыдущий продуктовый PR паритета.
- [Заполнение batch 7](model-parity-fill-batch7.md) — предыдущий PR гейта, где
  `presetEqualizerProfile` был описан как `missing`.
- [Baseline дедупликации](dedup-baseline.md)
