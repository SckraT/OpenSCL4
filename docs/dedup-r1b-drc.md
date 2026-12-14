# R1b. Общие вычисления DRC

**База:** `9dca6b363440f493bb5fae21a10be04d1401fd6e` (`origin/master`, после R1a #406).
**Ветка:** `codex/r1b-drc`, worktree `D:\OpenSCL4-wt\r1b-drc`.
**Объём:** только вычисления DRC в `core/crates/models/src` и этот документ. Публичные сигнатуры, эталоны, golden-кадры, parity-матрица и `docs/dedup-baseline.md` не менялись.

## 1. Что объединено

В существующем `core/crates/models/src/drc.rs` оставлена одна матрица `BAND_COEFFICIENTS`
(все восемь прежних копий совпали посимвольно после удаления комментариев и пробелов),
коэффициенты `SMALLER_COEFFICIENT`/`LARGER_COEFFICIENT`, `INVISIBLE_BANDS` и два общих
помощника:

- `active_band_totals(&[i16; N]) -> [f64; 8]` — один проход по первым восьми полосам:
  деление на 10, две вычитающие ветви (индекс 2 для полос 1/3 и индекс 5 для полос 4/6)
  и накопление в прежнем порядке.
- `legacy_rounded_tenths([f64; 8]) -> [i16; 8]` — общий шаг `(x / 10.0) * 10.0` с
  `.round()` для семи реализаций.

`drc::apply_drc` теперь сам использует этих помощников, затем явно заполняет скрытые
полосы `0`/`-120` и применяет clamp. Остальные реализации сохраняют свои точки входа и
делегируют только совпадающую часть.

| Реализация                        | Как использует общее                                          | Что осталось явным                                                                                                                                           |
| --------------------------------- | ------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `device_state::apply_drc`         | делегирует `crate::drc::apply_drc`                            | 10 полос, скрытые `0`/`-120`, clamp `-120..=134`; публичная сигнатура сохранена                                                                              |
| `drc::apply_drc`                  | `active_band_totals` + `legacy_rounded_tenths`                | 10 полос, скрытые `INVISIBLE_BANDS` = `[0, -120]`, финальный clamp                                                                                           |
| `dual::apply_drc`                 | делегирует `crate::drc::apply_drc`                            | 10 полос, скрытые `0`/`-120`, clamp; приватная сигнатура и вызовы сохранены                                                                                  |
| `a3931::apply_drc`                | `active_band_totals` + `legacy_rounded_tenths`, затем clamp   | 8-полосный результат `[i16; 8]`, скрытых слотов нет                                                                                                          |
| `separate_identity::apply_drc`    | `active_band_totals` + `legacy_rounded_tenths`                | 8 полос, **без clamp**; отсутствие ограничения явно и в коде, и в комментарии                                                                                |
| `dual_with_peers::drc_bands`      | байты → `band_gain` → `crate::drc::apply_drc` → `band_byte`   | байтовое представление; скрытые байты `120` и `0` (усиления `0` и `-120`); входные байты 8 и 9 по-прежнему не влияют                                         |
| `settings_values::drc_band_bytes` | `crate::drc::apply_drc(...).map(EqualizerSetting::band_byte)` | 10-байтовый вывод, кодирование `gain + 120`; скрытые байты `120` и `0`                                                                                       |
| `a3949::drc_curve`                | только `active_band_totals`                                   | **прямое `.round()`** вместо `legacy_rounded_tenths`, clamp `-120.0..=134.0` до приведения к `i16`, 10 полос, хвост из `DRC_DEFAULT_BANDS` циклом `.skip(8)` |

`equalizer_with_drc::drc_gains` не менялся: он по-прежнему вызывает `crate::apply_drc`,
который указывает на `device_state::apply_drc`, а тот теперь делегирует в `drc::apply_drc`.
Сигнатуры всех восьми функций, `drc_gains` и `write_body` не изменились; новых экспортов
из корня crate нет, `drc` остаётся приватным модулем. `ACTIVE_BAND_COUNT` — внутренняя
константа того же модуля.

## 2. Почему результаты те же

- Восемь матриц коэффициентов до переноса сверены посимвольно (после нормализации
  комментариев и пробелов): все совпали. Выражения вычитаний
  `adjustments[2] * 0.81 * SMALLER_COEFFICIENT` и
  `adjustments[5] * 0.81 * SMALLER_COEFFICIENT` не менялись.
- Порядок накопления сохранён: полосы 0–7 в порядке индексов, начиная с `0.0`; ветви
  вычитания для полос 1/3 и 4/6 те же. `active_band_totals` читает только первые восемь
  значений, поэтому входные скрытые слоты по-прежнему игнорируются.
- Семь реализаций используют общий `legacy_rounded_tenths`
  (`((x / 10.0) * 10.0).round() as i16`). `a3949::drc_curve` его не вызывает: его
  `accumulated.round().clamp(-120.0, 134.0) as i16` оставлен дословно, поэтому полоса 6
  общего вектора по-прежнему даёт 20 против 21 у остальных.
- `separate_identity::apply_drc` возвращает общий округлённый результат без clamp;
  `a3931::apply_drc` применяет clamp к восьми полосам. `dual_with_peers::drc_bands`
  декодирует и кодирует байты теми же `band_gain`/`band_byte`, что и раньше;
  `settings_values::drc_band_bytes` по-прежнему отдаёт байты через `band_byte`.
  Скрытые полосы `drc::apply_drc` те же, что были у device_state/dual/settings_values:
  усиления `0` и `-120`, то есть байты `120` и `0` после кодирования.
- Все 43 characterization-теста R1a сохранены и зелёные; добавлен один тест
  `drc::tests::shared_totals_keep_both_recorded_roundings`, который на общем векторе
  проверяет обе зафиксированные формулы округления через общий проход. В тестовом модуле
  `device_state` добавлен импорт `EQUALIZER_MAX_GAIN`: product-код больше не использует его
  напрямую, потому что расчёт перенесён в `drc`.
- Исходящие кадры и результаты записей не изменились: полные наборы тестов моделей,
  session, transport-mock и diagnostics зелёные; `model_parity_surfaces.py --report` до и
  после совпал побайтово, `--check` зелёный. Эталоны, golden-кадры, пресеты и parity-матрица
  не редактировались; `git diff --name-only` содержит только восемь файлов `models/src` и
  этот документ.

## 3. Метрики

Снято `python scripts/dedup_metrics.py --over 1500` на базе и после изменения.

| Показатель                       | База           | После          | Δ    |
| -------------------------------- | -------------- | -------------- | ---- |
| product-строк всего              | 105 687        | 104 967        | −720 |
| product-строк `core/crates`      | 31 800         | 31 080         | −720 |
| physical-строк всего             | 207 747        | 207 041        | −706 |
| source / product / test файлы    | 710 / 639 / 71 | 710 / 639 / 71 | 0    |
| product-файлов больше 1500 строк | 0              | 0              | 0    |

`git diff --stat` по восьми исходным файлам: +98 / −804 строк (включая добавленный тест и
импорт в тестовом модуле). `docs/dedup-baseline.md` не менялся; его обновляет lead.

## 4. Гейт

| Команда                                                                                                                                        | Результат                                                         |
| ---------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------- |
| `cargo test --locked -p openscl4-models -p openscl4-session -p openscl4-transport-mock`                                                        | OK: 63 цели, 1443 passed, 0 failed (на базе 1442; +1 тест helper) |
| `cargo test --locked -p openscl4-models --no-default-features`                                                                                 | OK: 21 цель, 588 passed, 0 failed (на базе 587; +1 тест helper)   |
| `cargo test --locked -p openscl4-protocol --test conformance`                                                                                  | OK: 1 passed, 0 failed                                            |
| `cargo test --locked -p openscl4-diagnostics`                                                                                                  | OK: 37 passed, 0 failed                                           |
| `cargo clippy --locked -p openscl4-models -p openscl4-session -p openscl4-transport-mock -p openscl4-diagnostics --all-targets -- -D warnings` | OK, предупреждений нет                                            |
| `cargo fmt --all --check`                                                                                                                      | OK                                                                |
| `python -m unittest discover -s scripts/tests`                                                                                                 | OK: 113 тестов                                                    |
| `python scripts/model_parity_surfaces.py --report`                                                                                             | отчёт до и после идентичен                                        |
| `python scripts/model_parity_surfaces.py --check`                                                                                              | green                                                             |
| `cargo build --locked -p openscq30-desktop --bin openscl4`                                                                                     | OK                                                                |

Непройденных проверок нет.

## 5. Риски и границы

- Поведение не должно измениться: арифметика, порядок операций и все различия реализаций
  сохранены, что подтверждено characterization-тестами, полным тестовым гейтом и
  неизменным parity-отчётом. Отдельного аппаратного прогона в R1b не было.
- Общая часть теперь одна: будущее изменение матрицы или прохода в `drc.rs` затронет семь
  реализаций одновременно. Это ожидаемое свойство R1b, но требует прогона всех восьми
  наборов тестов. `a3949` намеренно остаётся отдельным по округлению и не должен
  подключаться к `legacy_rounded_tenths`.
- `separate_identity` без clamp, 8-полосные writer'ы и байтовые представления
  `dual_with_peers`/`settings_values` оставлены явными; при будущей правке их нельзя
  «унифицировать» с общим ten-band путём без нового доказательства эквивалентности.
- Вне объёма: `docs/dedup-baseline.md`, `docs/dedup-r1a-drc.md`, legacy-реализация в
  `lib/`, эталонные кадры и parity-матрица.
