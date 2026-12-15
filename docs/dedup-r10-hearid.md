# R10. Общие части HearID и ограничителя громкости A3035/A3040

**База:** `b9f07ac00b95d18e5d30a27ee01d9ac786f5ff0f` (`origin/master` после R2 #410).
**Ветка:** `codex/r10-hearid`, worktree `D:\OpenSCL4-wt\r10-hearid`, `CARGO_TARGET_DIR=D:\OpenSCL4-target\r10-hearid`.
**Объём:** только `core/crates/models/src`, `core/crates/models/tests/a3035_a3040.rs` и этот
документ. Публичные сигнатуры, эталоны, golden-кадры, parity-матрица и `docs/dedup-baseline.md`
не менялись.

## 1. Сопоставление до изменения

Сравнены обе модели после подстановки их собственных констант смещений и длины блока.

| Часть                                    | A3035                                                                 | A3040                                                                 | Вывод                                                                                    |
| ---------------------------------------- | --------------------------------------------------------------------- | --------------------------------------------------------------------- | ---------------------------------------------------------------------------------------- |
| Кодирование необязательного HearID-блока | `voice_prompt_bytes(&[u8]) -> [u8; 10]`                               | `hear_id_block(&[u8]) -> [u8; 10]`                                    | Тела совпадают; вынесено как `hear_id_block`                                             |
| Тип HearID                               | `mapped_hear_id_type(u8) -> u8`                                       | `mapped_hear_id_type(u8) -> u8`                                       | Совпадает; вынесено                                                                      |
| Ограничитель громкости                   | `limit_high_volume(body)` читает `A3035_LIMIT_HIGH_VOLUME` = `87..90` | `limit_high_volume(body)` читает `A3040_LIMIT_HIGH_VOLUME` = `67..70` | Поля разбираются одинаково; вынесен разбор трёхбайтового блока, смещения остались явными |
| Тело записи эквалайзера                  | `equalizer_write_body` — 53 байта, один блок каждого вида             | `equalizer_write_body` — 93 байта, два канала и повторы               | Разные раскладки и порядок; не объединялись                                              |
| `equalizer_setting`                      | читает `A3035_EQUALIZER_PRESET`/`A3035_EQUALIZER_BANDS`               | читает `A3040_EQUALIZER_PRESET`/`A3040_EQUALIZER_BANDS`               | Совпадает после подстановки смещений, но это декодер эквалайзера, а не R10; не менялся   |
| `state_serial`, `has_confirmed_layout`   | длина 95 и своя константа                                             | длина 142 и своя константа                                            | Общие по форме, но не относятся к HearID/ограничителю; не менялись                       |

Различающиеся смещения и размеры, которые остались в моделях:

| Поле                 | A3035            | A3040                                      |
| -------------------- | ---------------- | ------------------------------------------ |
| Длина состояния      | 95               | 142                                        |
| `HEAR_ID_VOLUME`     | `38..48`         | `78..98` (два канала по 10 байт)           |
| `HEAR_ID_TIME`       | `48..52`         | `98..102`                                  |
| `HEAR_ID_TYPE`       | `52`             | `102`                                      |
| `HEAR_ID_CUSTOM`     | `53..63`         | `103..123` (запись повторяет первый канал) |
| `HEAR_ID_GENRE`      | `63` (один байт) | `133..135` (два байта)                     |
| `LIMIT_HIGH_VOLUME`  | `87..90`         | `67..70`                                   |
| Длина тела записи EQ | 53               | 93                                         |

Обе модели также по-разному собирают тело записи эквалайзера. A3035 пишет пресет, жанр с
нулевым вторым байтом, одну запрошенную кривую, `FF FF 00`, блок HearID volume, время, тип,
блок HearID custom, один DRC и завершающий ноль. A3040 пишет пресет, два байта жанра, две копии
запрошенной кривой, `00 01 00`, два канала HearID volume, время, тип, две копии первого канала
HearID custom, две копии DRC и завершающий ноль. Поэтому общий `equalizer_write_body` требовал бы
ветвления по модели и скрыл бы эти различия; он оставлен отдельным в каждой модели.

## 2. Что вынесено

Добавлен приватный модуль `core/crates/models/src/hear_id.rs`:

- `hear_id_block(&[u8]) -> [u8; 10]` — прежнее поведение обоих помощников: если первый байт
  `FF`, результат — девять `FF` и ноль последним байтом (остальные входные байты не важны);
  иначе десять байт копируются как есть, без нормализации и ограничений диапазона.
- `mapped_hear_id_type(u8) -> u8` — прежнее отображение: `0..=2` сохраняются, остальные значения
  дают `Initial` (0).

В `settings_values.rs` рядом с `decode_flag` и `auto_power_off_fields` добавлен
`limit_high_volume_fields(&[u8]) -> Option<LimitHighVolume>`: блок ровно из трёх байт, строгий
флаг включения `0`/`1`, `db_limit` передаётся без проверки сетки, скорость обновления
разбирается через `VolumeLimitRefreshRate::decode` (`0`/`1`/`2`). Короткий или длинный блок,
неизвестный флаг или неизвестная скорость дают `None`; отсутствующий блок так же даёт `None`.

Обе модели вызывают общие помощники, но свои смещения передают явно:

- A3035: `crate::limit_high_volume_fields(body.get(A3035_LIMIT_HIGH_VOLUME)?)`,
  `crate::hear_id_block(&state[HEAR_ID_VOLUME])`, `crate::hear_id_block(&state[HEAR_ID_CUSTOM])`.
- A3040: `crate::limit_high_volume_fields(body.get(A3040_LIMIT_HIGH_VOLUME)?)`, тот же
  `hear_id_block` для каждого из двух каналов volume и для первого канала custom, который затем
  повторяется в обоих слотах.

В корне crate добавлены только приватные `mod hear_id;` и `use hear_id::{hear_id_block,
mapped_hear_id_type};`; к `use settings_values` добавлен `limit_high_volume_fields`. Публичных
экспортов и сигнатур нет. Из моделей удалены локальные `voice_prompt_bytes`/`hear_id_block`,
оба `mapped_hear_id_type` и ставший ненужным импорт `VolumeLimitRefreshRate`; логика тела записи,
порядок байтов и проверки не менялись.

Обработка отсутствующих полей и границы сохранены явно:

- `decode_state` до чтения HearID/ограничителя отвергает состояние короче `STATE_LENGTH` с
  `IncompleteState`; для точной длины оба блока присутствуют.
- `limit_high_volume` по-прежнему использует `body.get(...)` — при нехватке байт возвращается
  `None`, а не паника; новый помощник возвращает `None` и для блока не из трёх байт.
- `equalizer_write_body` по-прежнему требует `has_confirmed_layout(state)` (ровно измеренную
  длину) и иначе возвращает `InvalidEqualizerWrite` до сборки тела.
- Отсутствующий HearID-блок в состоянии (маркер `FF` в первом байте) кодируется как девять `FF`
  и ноль последним байтом; это поведение проверено для A3035 и для каждого канала A3040.

Исходящие байты и подтверждение применения не менялись: все прежние полнобайтовые ожидания
эталонных тел и тесты `session/tests/a3035_a3040.rs` остались без правок и зелёные. В частности,
подтверждение идёт по свежему состоянию: `confirms_the_high_volume_refresh_rate_only_from_a_documented_read_back`,
`confirms_the_remaining_a3035_settings_from_fixed_states`,
`confirms_the_remaining_a3040_settings_from_fixed_states`,
`confirms_the_a3035_custom_equalizer_from_fixed_states`,
`confirms_the_a3040_custom_equalizer_from_fixed_states`,
`an_unchanged_fixed_state_does_not_confirm_the_equalizer_write`.

## 3. Характеризация до изменения

До изменения продукта отдельным коммитом `5990b11f` (`test(models): characterize the
A3035/A3040 HearID helpers (#312)`) добавлены семь тестов в
`core/crates/models/tests/a3035_a3040.rs`. На неизменённом коде они прошли: 31 из 31 теста файла
(было 24). После выноса те же 31 из 31 зелёные, файл тестов между коммитами не менялся.

- `writes_the_a3035_present_hear_id_blocks_verbatim` — присутствующие блоки volume/custom,
  время, тип и жанр попадают в точные места 53-байтового тела без изменений.
- `writes_the_a3040_present_hear_id_blocks_in_its_channel_layout` — 93-байтовое тело, два канала
  volume, повтор первого канала custom, два байта жанра, повторы кривой и DRC.
- `encodes_an_absent_hear_id_block_as_nine_ff_bytes_and_a_zero_last_byte` — маркер `FF` с
  ненулевыми хвостами даёт девять `FF` и ноль; у A3040 каналы кодируются независимо.
- `maps_unknown_hear_id_types_to_initial_for_both_models` — байты `0..=2` сохраняются, `3`,
  `FE`, `FF` дают `0`; проверено на обоих смещениях типа.
- `reads_the_limiter_block_at_each_models_offsets_without_limit_range_checks` — разные смещения
  `87..90`/`67..70`, `db_limit` читается без проверки диапазона (`0`, `75`, `100`, `255`).
- `rejects_a_state_that_ends_before_the_hear_id_or_limiter_blocks` — короткое состояние даёт
  `IncompleteState`, а не частично собранное состояние.
- `rejects_equalizer_writes_unless_the_state_has_the_exact_confirmed_layout` — длина состояния
  на байт меньше или больше отвергается с `InvalidEqualizerWrite` для обеих моделей.

После выноса добавлены два небольших теста самих помощников:
`hear_id::tests::block_encoding_keeps_the_absent_marker_and_type_mapping` и
`settings_values::tests::limiter_fields_reject_missing_or_unknown_values`. Они фиксируют
отсутствие/лишние байты блока ограничителя, неизвестные флаг и скорость, а также отсутствие
нормализации содержимого HearID-блока.

## 4. Метрики

Снято `python scripts/dedup_metrics.py --over 1500` на базе и после изменения.

| Показатель                       | База `b9f07ac00` | После          | Δ               |
| -------------------------------- | ---------------- | -------------- | --------------- |
| product-строк всего              | 104 167          | 104 159        | −8              |
| product-строк `core/crates`      | 30 280           | 30 272         | −8              |
| physical-строк всего             | 206 254          | 206 491        | +237            |
| source / product / test файлы    | 711 / 639 / 72   | 712 / 640 / 72 | +1 product-файл |
| product-файлов больше 1500 строк | 0                | 0              | 0               |

Прирост физических строк: +209 характеризационные тесты, +46 новый модуль (27 product-строк после
исключения `#[cfg(test)]`), +31 `limit_high_volume_fields` и helper-тест в `settings_values.rs`,
+3 в `lib.rs` и −52 удалённые копии в моделях, итого +237. Product-строки сократились на 8 за счёт
переноса общих помощников. `core/crates` — 137/71/66 после против 136/70/66 на базе.
`docs/dedup-baseline.md` не менялся.

## 5. Гейт

| Команда                                                                                                                                        | Результат                          |
| ---------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------- |
| `cargo test --locked -p openscl4-models -p openscl4-session -p openscl4-transport-mock`                                                        | OK: 63 цели, 1454 passed, 0 failed |
| `cargo test --locked -p openscl4-models --no-default-features`                                                                                 | OK: 21 цель, 599 passed, 0 failed  |
| `cargo test --locked -p openscl4-protocol --test conformance`                                                                                  | OK: 1 passed, 0 failed             |
| `cargo test --locked -p openscl4-diagnostics`                                                                                                  | OK: 37 passed, 0 failed            |
| `cargo clippy --locked -p openscl4-models -p openscl4-session -p openscl4-transport-mock -p openscl4-diagnostics --all-targets -- -D warnings` | OK, предупреждений нет             |
| `cargo fmt --all --check`                                                                                                                      | OK                                 |
| `python -m unittest discover -s scripts/tests`                                                                                                 | OK: 113 тестов                     |
| `python scripts/model_parity_surfaces.py --report`                                                                                             | отчёт до и после идентичен         |
| `python scripts/model_parity_surfaces.py --check`                                                                                              | green                              |
| `cargo build --locked -p openscq30-desktop --bin openscl4`                                                                                     | OK                                 |

Непройденных проверок нет.

## 6. Риски и границы

- Общий `hear_id_block` теперь один; его изменение одновременно затронет обе модели. Смещения,
  длины тел записи и различия каналов остались в моделях, поэтому «унифицировать» сборку тела
  записи A3035/A3040 без нового сравнения нельзя.
- `limit_high_volume_fields` вынесен только для пары A3035/A3040. Похожие трёхбайтовые разборы
  есть у A3062, A3947, A3955, A3957 и D1202, а похожие помощники HearID с иной семантикой — у
  других семейств; они в R10 не менялись и требуют отдельного доказательства при будущем
  расширении.
- `equalizer_setting` и общие по форме `state_serial`/`has_confirmed_layout` намеренно не
  тронуты: это не HearID и не ограничитель громкости. При отдельной задаче их можно сравнивать
  заново, с той же проверкой смещений.
- Поведение подтверждено характеризацией до изменения, полным тестовым гейтом и неизменным
  parity-отчётом; аппаратного прогона в R10 не было.
- Вне объёма: `docs/dedup-baseline.md`, legacy-реализация в `lib/`, эталонные кадры и
  parity-матрица.
