# R9. Общие тестовые данные desktop-пилота

**База:** `8c751bbb0cc597703f8bbcbf4e11d6573d768514` (`origin/master`).
**Ветка:** `codex/r9-fixtures`, worktree `D:\OpenSCL4-wt\r9-fixtures`.
**Объём:** только тесты и этот отчёт; product-код, Slint-разметка, эталоны и
`docs/dedup-baseline.md` не менялись. UIA не запускался: production/UI не менялись,
для R9 он не требуется.

## 1. Что объединено

Общая подготовка вынесена в новый `#[cfg(test)]`-модуль
`desktop/src/pilot/test_fixtures.rs`. Сценарии и их проверки остались в исходных
тестовых модулях.

| Хелпер                             | Было                                                                                                                                  | Стало                                                                                                                                                                                          |
| ---------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `a3954_state()`                    | 5 копий: `app_eq.rs`, `app_modes.rs`, `app_settings.rs`, `app_wiring.rs`, `banner.rs`                                                 | одна `test_fixtures::a3954_state()`; все пять тестовых модулей импортируют её                                                                                                                  |
| `a3949_state()`                    | 3 копии: `app_eq.rs`, `app_modes.rs`, `app_wiring.rs`                                                                                 | одна `test_fixtures::a3949_state()`                                                                                                                                                            |
| `state_from_fixture(model, bytes)` | локальная в `app_modes.rs`; та же обвязка декодирования повторялась в `a3954_state`/`a3949_state` и в `a3062_state` (`app_wiring.rs`) | одна `test_fixtures::state_from_fixture`; через неё декодируются A3954, A3949, A3062 и остальные фикстуры `app_modes.rs`                                                                       |
| `headless_window() -> AppWindow`   | 2 копии: `app_settings.rs` (без seed) и `app_wiring.rs` (с `seed_state(&window, EarbudsColor::Silver)`)                               | одна `test_fixtures::headless_window()` только открывает окно на software-платформе; в `app_wiring.rs` остался явный `seeded_headless_window()` с тем же seed; 60 вызовов переименованы в него |

Итого ушло 7 дублирующихся определений: 4 `a3954_state`, 2 `a3949_state` и одна
`headless_window`, не считая общей обвязки декодирования и её использования в
`a3062_state`.

У стенда свой `HeadlessWindow` (`desktop/src/pilot/tests.rs`,
`headless_window() -> HeadlessWindow`) не тронут и с `AppWindow`-фикстурой не
смешивается.

## 2. Строки и метрика

Счётчик `python scripts/dedup_metrics.py --over 1500` до и после изменения:

| Область             | Source-файлов (до → после) | Product-файлов (до → после) | Тестовых файлов (до → после) | Product-строк (до → после) | Физических строк (до → после) |
| ------------------- | -------------------------: | --------------------------: | ---------------------------: | -------------------------: | ----------------------------: |
| `core/crates`       |                  136 → 136 |                     70 → 70 |                      66 → 66 |            31 800 → 31 800 |               97 157 → 97 157 |
| `lib`               |                  525 → 525 |                   521 → 521 |                        4 → 4 |            50 231 → 50 231 |               65 598 → 65 598 |
| `desktop/src/pilot` |                    25 → 26 |                     24 → 24 |                        1 → 2 |            15 105 → 15 105 |               35 776 → 35 674 |
| `desktop/ui`        |                    24 → 24 |                     24 → 24 |                        0 → 0 |              8 551 → 8 551 |                 8 551 → 8 551 |
| **Итого**           |              **710 → 711** |               **639 → 639** |                  **71 → 72** |      **105 687 → 105 687** |         **207 082 → 206 980** |

Product-строки не изменились. Новый `test_fixtures.rs` объявлен как
`#[cfg(test)] mod test_fixtures;`, поэтому счётчик относит его к тестовым файлам.
Файлов свыше 1500 product-строк нет.

Пофайловые физические строки:

| Файл                                 |       Было |      Стало |        Δ |
| ------------------------------------ | ---------: | ---------: | -------: |
| `desktop/src/pilot/app_eq.rs`        |      1 846 |      1 814 |      −32 |
| `desktop/src/pilot/app_modes.rs`     |      1 716 |      1 684 |      −32 |
| `desktop/src/pilot/app_settings.rs`  |      2 888 |      2 851 |      −37 |
| `desktop/src/pilot/app_wiring.rs`    |      9 695 |      9 641 |      −54 |
| `desktop/src/pilot/banner.rs`        |        573 |        558 |      −15 |
| `desktop/src/pilot/mod.rs`           |      1 012 |      1 014 |       +2 |
| `desktop/src/pilot/test_fixtures.rs` |          0 |         66 |      +66 |
| **Итого**                            | **17 730** | **17 628** | **−102** |

## 3. Поведение и риски

- `a3954_state()` и `a3949_state()` возвращают тот же `DeviceState`: те же
  `core/data/*-pilot-state.bin`, тот же драйвер и тот же `FrameDecoder`.
  У общего декодера общее `expect`-сообщение при повреждённой фикстуре; успешные
  сценарии и проверки не менялись.
- `app_settings.rs` получает окно без seed, как и раньше; `app_wiring.rs` —
  с `seed_state(&window, EarbudsColor::Silver)`, как и раньше. Установка
  software-платформы и взятие блокировки окна общие; различия сценариев остались
  в тестовых модулях. `reopened_window()` по-прежнему открывает второе окно
  через `AppWindow::new()` без повторной установки платформы.
- `HeadlessWindow` стенда, production-пути, Slint-разметка, публичный API и
  эталоны не затронуты: новый модуль компилируется только под `cfg(test)`,
  видимость его хелперов — `pub(super)`.
- Риск механической замены 60 вызовов в `app_wiring.rs` покрыт компилятором и
  полным тестовым гейтом. Тестовый набор не уменьшился: 891 passed + 2 ignored
  в `openscq30-lib` + `openscq30-desktop` совпадает с базой.

## 4. Гейт

| Команда                                                                                                         | Результат                                                     |
| --------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------- |
| `cargo test --locked -p openscq30-lib -p openscq30-desktop`                                                     | OK: 891 passed, 0 failed, 2 ignored (doctests)                |
| `cargo test --locked -p openscl4-models -p openscl4-session`                                                    | OK: 1 391 passed, 0 failed                                    |
| `cargo clippy --locked -p openscq30-lib -p openscq30-desktop -p openscq30-android --all-targets -- -D warnings` | OK, предупреждений нет                                        |
| `cargo fmt --all --check`                                                                                       | OK                                                            |
| `python -m unittest discover -s scripts/tests -v`                                                               | OK: 113 тестов                                                |
| `python scripts/model_parity_surfaces.py --check`                                                               | green                                                         |
| `python scripts/model_parity_surfaces.py --report`                                                              | Blocking rows: 0 (missing 0, unknown 0)                       |
| `cargo build --locked -p openscq30-desktop --bin openscl4`                                                      | OK                                                            |
| `python scripts/dedup_metrics.py --over 1500`                                                                   | product-строки 105 687 (как на базе), файлов свыше 1500 нет   |
| Windows UIA (`scripts/pilot-app-check.ps1`)                                                                     | не запускался: production/UI не менялись, для R9 не требуется |

Логи гейта лежат вне репозитория: `D:\OpenSCL4-target\r9-fixtures\gate-*.log`.
Итоговый SHA ветки фиксируется в PR.
