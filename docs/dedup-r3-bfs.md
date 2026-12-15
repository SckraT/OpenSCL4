# R3b. Общий обход `bfs_bidirectional` для планировщиков миграции звуковых режимов

**База:** `20382600c6a56d4b3ce360be906ca1e1816728e2` (`origin/master` после R3a, R5 и R10).
**Ветка:** `codex/r3b-bfs`, worktree `D:\OpenSCL4-wt\r3b-bfs`.
**Объём:** `core/crates/models/src/{dual,a3947,a3955,a3957,a3959}.rs` и этот документ.
Публичные сигнатуры, golden-фикстуры, parity-матрица, `docs/dedup-baseline.md`, `a3949`,
`a3953` и одношаговая ветка A3936/A3968 не менялись.

## 1. Что вынесено

В `core/crates/models/src/dual.rs` (строки 317–340) добавлен общий помощник
`migration_path<S>(from, to, successors)`. Модуль `dual` приватный, поэтому `pub fn` в нём
не добавляет публичного имени наружу. Помощник принимает семейную функцию соседей
`Fn(&S, &S) -> Vec<S>` и выполняет общий для пяти семейств обход:

- вызывает `pathfinding::directed::bfs::bfs_bidirectional(from, to, ...)` с прежними двумя
  направлениями: `successors(current, to)` в прямом поиске и `successors(current, from)` в
  обратном (эквивалент бывших `migration_successors(current, &to)` и
  `migration_successors(current, &from)`);
- превращает `None` в `ModelError::InvalidSoundModeWrite`;
- отбрасывает стартовое состояние через `path.remove(0)` и возвращает оставшийся путь.

Пять семейств сохранили свои функции соседей и вызывают помощник одной строкой:

| Семейство | Вызов помощника | Функция соседей        |
| --------- | --------------- | ---------------------- |
| A3947     | `a3947.rs:485`  | `migration_successors` |
| A3955     | `a3955.rs:513`  | `migration_successors` |
| A3957     | `a3957.rs:426`  | `migration_successors` |
| A3959     | `a3959.rs:495`  | `migration_successors` |
| A3952     | `dual.rs:549`   | `a3952_successors`     |

## 2. Что осталось в семействах и сохранено явно

Правила переходов и соседей не переносились и не нормализовались. В семействах остались
`MigrationState`/`A3952MigrationState`, преобразования `from_controls`/`from_raw`/`from_block`
и `controls`/`block`, функции изменения одного поля, `MIGRATION_REQUIREMENTS`,
`MIGRATION_CHILDREN`, `A3952_MIGRATION_REQUIREMENTS`, `A3952_MIGRATION_CHILDREN`,
`interesting_reachable_nodes`/`a3952_reachable_nodes` и
`migration_successors`/`a3952_successors`.

Порядок полей, детей и значений требований не менялся: `interesting_reachable_nodes` всё так
же обходит корни по индексам, детей рекурсивно в порядке объявления и значения требований в
порядке массива, с дедупликацией пар `(index, value)`. Поэтому порядок соседей и выбор
равного кратчайшего пути прежние: A3947, A3955, A3957 и A3952 идут через ambient 1, A3959 —
через ambient 0. Порядок детей остался явным в каждом семействе:

| Семейство | Дети в порядке планировщика                                                                                  |
| --------- | ------------------------------------------------------------------------------------------------------------ |
| A3947     | `0 → [transparency, noise_canceling, wind]`; `2 → [transportation, manual, adaptive, environment_detection]` |
| A3955     | `0 → [transparency, noise_canceling, wind]`; `2 → [adaptive, manual, multi_scene]`                           |
| A3957     | `0 → [transparency, noise_canceling, wind]`; `2 → [adaptive, manual, transportation, adaptive_sensitivity]`  |
| A3959     | `0 → [noise_canceling, wind]`; `1 → [adaptive, manual, multi_scene]`                                         |
| A3952     | `0 → [transparency, noise_canceling, wind]`; `2 → [manual, adaptive]`                                        |

Сохранены и различия поведения:

- ранний выход при совпавшем запросе (`from == to`) остаётся в каждом семействе до вызова
  помощника; у A3952 сначала срабатывает `submode_matches` в `submode_write_steps`, затем
  проверка `from_block` и внутренний `from == to` в `a3952_submode_steps`;
- A3947, A3955 и A3959 после получения пути проверяют только изменённые не-запрошенные поля
  и пропускают `FIELD_PRESERVED` (A3947 — `wind`; A3955 и A3959 — `wind` и
  `adaptive_sensitivity`); неизменённые неизвестные байты переносятся как есть, а
  переписываемые дают прежний `UnknownSoundModeField` с прежним именем поля;
- A3957 проверяет весь блок в `from_controls`/`validated_controls` до сравнения «без
  изменений» и до планирования; A3952 проверяет весь блок в `check_submode_fields` внутри
  `A3952MigrationState::from_block`;
- публичные сигнатуры и типы шагов не менялись: `Vec<[u8; 7]>` у A3947, A3955, A3957 и
  A3959, `Vec<[u8; 6]>` у A3952;
- одношаговая ветка `SubmodeLayout::Single` для A3936/A3968, отдельный
  `a3953::wind_noise_write` и A3949 не затрагивались.

## 3. Тесты

Шесть тестов R3a остались без изменений и зелёные: пять интеграционных
`mode_migration_schedulers::tests::a*_scheduler_pins_golden_paths_ties_and_refusals` и unit-тест
A3959 `migration_steps_refuse_an_undocumented_control_block_before_any_step`.

В `dual.rs::tests` добавлены три unit-теста общего помощника (эквивалентные проверки формы
вынесенного обхода):

- `migration_path_strips_the_start_and_keeps_the_successor_order` — старт исключён из
  результата, а порядок соседей выбирает один из двух равных путей;
- `migration_path_uses_the_goal_forward_and_the_start_backward` — игрушечный граф, который
  находится только при передаче `to` в прямой поиск и `from` в обратный; подмена цели любой
  из двух closure ломает тест (golden-кадры, как отмечено в R3a §3.2, одиночную подмену не
  различают);
- `migration_path_refuses_an_unreachable_goal` — недостижимая цель даёт
  `Err(ModelError::InvalidSoundModeWrite)`.

Golden-наборы и parity-матрица не менялись. `python scripts/model_parity_surfaces.py --report`
до и после совпадает побайтово (SHA-256
`DADB9C2199474263E4B40B6BC7F83EFF2BB4724ED9A949094A076E8A57119F41`), `--check` — `green`.
`core/data` и существующие тестовые файлы не менялись; golden-тесты session/models входят в
пройденный гейт.

## 4. Метрики

`python scripts/dedup_metrics.py --over 1500` на базе и после:

| Показатель                       | База       | После      | Δ   |
| -------------------------------- | ---------- | ---------- | --- |
| product-строк всего              | 104 081    | 104 071    | -10 |
| product-строк `core/crates`      | 30 194     | 30 184     | -10 |
| physical-строк всего             | 208 668    | 208 694    | +26 |
| physical-строк `core/crates`     | 98 845     | 98 871     | +26 |
| source / product / test файлы    | 716/641/75 | 716/641/75 | 0   |
| product-файлов больше 1500 строк | 0          | 0          | 0   |

Product-строки уменьшились на 10 за счёт удаления пяти копий вызова BFS; прирост physical-строк
дал helper с комментарием и три unit-теста в `#[cfg(test)]`. Файлов больше 1500 строк в
измеряемых областях нет.

## 5. Гейт

Логи лежат вне репозитория в `D:\OpenSCL4-target\r3b-bfs\*.log`.

| Команда                                                                                                                                        | Результат                            |
| ---------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------ |
| `cargo test --locked -p openscl4-models -p openscl4-session -p openscl4-transport-mock`                                                        | OK: 65 целей, 1 477 passed, 0 failed |
| `cargo test --locked -p openscl4-models --no-default-features`                                                                                 | OK: 23 цели, 622 passed, 0 failed    |
| `cargo test --locked -p openscl4-protocol --test conformance`                                                                                  | OK: 1 passed, 0 failed               |
| `cargo test --locked -p openscl4-diagnostics`                                                                                                  | OK: 43 passed, 0 failed              |
| `cargo clippy --locked -p openscl4-models -p openscl4-session -p openscl4-transport-mock -p openscl4-diagnostics --all-targets -- -D warnings` | OK, предупреждений нет               |
| `cargo fmt --all --check`                                                                                                                      | OK                                   |
| `python -m unittest discover -s scripts/tests -v`                                                                                              | OK: 113 тестов                       |
| `python scripts/model_parity_surfaces.py --check`                                                                                              | `model parity surface gate: green`   |
| `cargo build --locked -p openscq30-desktop --bin openscl4`                                                                                     | OK                                   |
| golden-кадры: `core/data` без изменений, golden и R3a-тесты в прогонах выше                                                                    | OK                                   |

## 6. Риски

Изменение механическое: публичные типы, порядок обхода, соседи, валидация, тексты ошибок и
формат кадров не менялись. Основной остаточный риск — как и до R3b, golden-кадры не
различают одиночную подмену цели одной из двух closure (R3a §3.2); теперь обе цели задаёт
один помощник, а новый unit-тест на игрушечном графе фиксирует, что прямой поиск получает
`to`, обратный — `from`. Новых публичных API, фикстур или parity-исключений нет.
