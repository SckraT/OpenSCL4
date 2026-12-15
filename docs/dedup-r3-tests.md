# R3a. Характеризационные тесты планировщиков миграции звуковых режимов

**База:** `b9f07ac00b95d18e5d30a27ee01d9ac786f5ff0f` (`origin/master` после R2 #410).
**Ветка:** `codex/r3-bfs-tests`, worktree `D:\OpenSCL4-wt\r3-bfs-tests`.
**Объём:** только тесты и этот отчёт. Product-код, golden-фикстуры, parity-матрица и
`docs/dedup-baseline.md` не менялись. R3b (общий обход `bfs_bidirectional`) не начат:
сначала текущее поведение пяти реализаций закреплено независимыми golden-байтами.

## 1. Что добавлено

- `core/crates/models/tests/mode_migration_schedulers.rs` — пять интеграционных
  тестов, по одному на семейство: `a3947_scheduler_pins_search_directions_ties_and_refusals`,
  `a3955_…`, `a3957_…`, `a3959_…`, `a3952_…` (полные имена — в файле). Каждый тест
  проходит публичный путь `ModelDriver::decode_confirmed_state` → `DeviceState` →
  `extended_submode_writes` (у A3959 — `a3959_submode_writes`).
- `core/crates/models/src/a3959.rs::tests::migration_steps_refuse_an_undocumented_control_block_before_any_step`
  — unit-тест для отказа приватного `migration_steps` на недокументированных сырых
  байтах. Публичный декодер A3959 отвергает неизвестные ambient/noise/multi-scene
  значения раньше планировщика, а packed-силы сохраняет в `raw`, поэтому этот отказ
  достижим только на уровне модуля.

Итого **6 новых тестов** (5 интеграционных + 1 unit). Все ожидаемые
последовательности — захардкоженные литеральные тела кадров `06 81` (`[u8; 7]`),
а не результат вызова планировщика или его помощников. Входные состояния получаются
из закоммиченных фикстур `core/data/*-pilot-state.bin` заменой только блока
звуковых режимов.

## 2. Порядок, который определяет кадры

Планировщик не сортирует поля, требования и детей: `interesting_reachable_nodes`
обходит корни в порядке индексов, затем рекурсивно детей в порядке объявления, а
значения требования — в порядке массива. Именно этот порядок задаёт очерёдность
соседей в `bfs_bidirectional` и выбирает один из равных кратчайших путей.

| Семейство | Поля `MigrationState` по индексам                                                                                     | Дети в порядке планировщика                                                                                  |
| --------- | --------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------ |
| A3947     | 0 ambient, 1 transparency, 2 noise_canceling, 3 transportation, 4 manual, 5 adaptive, 6 environment_detection, 7 wind | `0 → [transparency, noise_canceling, wind]`; `2 → [transportation, manual, adaptive, environment_detection]` |
| A3955     | 0 ambient, 1 transparency, 2 noise_canceling, 3 adaptive, 4 manual, 5 multi_scene, 6 wind, 7 adaptive_sensitivity     | `0 → [transparency, noise_canceling, wind]`; `2 → [adaptive, manual, multi_scene]`                           |
| A3957     | 0 ambient, 1 transparency, 2 noise_canceling, 3 adaptive, 4 manual, 5 transportation, 6 wind, 7 adaptive_sensitivity  | `0 → [transparency, noise_canceling, wind]`; `2 → [adaptive, manual, transportation, adaptive_sensitivity]`  |
| A3959     | 0 ambient, 1 noise_canceling, 2 adaptive, 3 manual, 4 multi_scene, 5 wind, 6 adaptive_sensitivity                     | `0 → [noise_canceling, wind]`; `1 → [adaptive, manual, multi_scene]`                                         |
| A3952     | 0 ambient, 1 transparency, 2 noise_canceling, 3 manual, 4 adaptive, 5 wind, 6 tail                                    | `0 → [transparency, noise_canceling, wind]`; `2 → [manual, adaptive]`                                        |

Требования, общие для всех пяти деревьев: wind требует ambient `[0, 1]`, transparency
— ambient `[1]`, noise_canceling — ambient `[0]`; остальные связи и их значения
остаются в семействах (`MIGRATION_REQUIREMENTS`/`MIGRATION_CHILDREN` и
`A3952_MIGRATION_*` в `dual.rs`). Существенные различия валидации:

- A3947, A3955, A3959: `MigrationState` строится без проверки всего блока; после
  построения плана проверяются только изменённые поля перехода, кроме запрошенного
  индекса и `FIELD_PRESERVED`. Неизменяемые неизвестные байты переносятся как есть.
  Сохраняемые поля: A3947 — `wind`; A3955 — `wind`, `adaptive_sensitivity`;
  A3959 — `wind`, `adaptive_sensitivity`.
- A3957: `from_controls`/`validated_controls` проверяют все семь байт сразу, до
  сравнения «без изменений» и до планирования. Допустимы только Manual и
  Transportation для noise canceling и Plane/Car для transportation; ошибки называют
  поле (`manual noise canceling strength`, `adaptive noise canceling strength`, …).
- A3952 (`dual::a3952_submode_steps`): `submode_matches` проверяется до валидации;
  для изменяющего запроса `check_submode_fields` проверяет весь блок (manual 1–3,
  adaptive 0–2, noise_canceling и transparency 0–1, ambient 0–2). `tail` — отдельный
  корень (индекс 6), который переносится без изменений. A3936/A3968 идут по
  одношаговой ветке `SubmodeLayout::Single` и здесь не меняются.

## 3. Golden-случаи

### 3.1. Равные кратчайшие пути

Для всех семейств, кроме A3959, дети ambient перечислены как
`[transparency, noise_canceling, wind]`: требование transparency
(`ambient == 1`) успевает положить в список соседей ambient 1 раньше, чем
noise_canceling положит ambient 0, поэтому wind из Normal (ambient 2) идёт через
Transparency. У A3959 transparency-ребёнка нет: noise_canceling первым кладёт
ambient 0, и wind идёт через NoiseCanceling. Альтернативный путь той же длины 3
существует в обоих случаях и в кадры не попадает.

| Семейство | Блок до                | Запрос                        | Ожидаемые тела `06 81` (по порядку)                                      |
| --------- | ---------------------- | ----------------------------- | ------------------------------------------------------------------------ |
| A3947     | `02 50 01 00 01 01 03` | `WindNoiseSuppression(false)` | `01 50 01 00 01 01 03` → `01 50 01 00 00 01 03` → `02 50 01 00 00 01 03` |
| A3955     | `02 51 01 00 01 ff 01` | `WindNoiseSuppression(false)` | `01 51 01 00 01 ff 01` → `01 51 01 00 00 ff 01` → `02 51 01 00 00 ff 01` |
| A3957     | `02 50 00 00 00 00 00` | `WindNoiseSuppression(true)`  | `01 50 00 00 00 00 00` → `01 50 00 00 01 00 00` → `02 50 00 00 01 00 00` |
| A3959     | `02 55 02 00 00 ff 01` | `WindNoiseSuppression(true)`  | `00 55 00 00 00 ff 01` → `00 55 00 00 01 ff 01` → `02 55 02 00 01 ff 01` |
| A3952     | `02 30 00 00 01 01`    | `WindNoiseSuppression(false)` | `01 30 00 00 01 01` → `01 30 00 00 00 01` → `02 30 00 00 00 01`          |

### 3.2. Оба направления `bfs_bidirectional`

Прямой поиск (`successors_fn` → `migration_successors(current, to)`) находит
встречу в tie-случаях выше, а также в переходах «войти в нужный ambient → изменить
поле → вернуть ambient»:

| Семейство | Прямой поиск: блок до / запрос                                 | Обратный поиск (`predecessors_fn`): блок до / запрос                         |
| --------- | -------------------------------------------------------------- | ---------------------------------------------------------------------------- |
| A3947     | `00 50 00 00 01 01 03` / `Transparency(VocalMode)`             | `01 50 01 00 01 01 03` / `NoiseCanceling(Adaptive)`                          |
| A3955     | `00 51 00 00 01 ff 01` / `Transparency(VocalMode)`             | `01 51 01 00 01 ff 01` / `NoiseCanceling(Adaptive)`                          |
| A3957     | `00 50 00 00 00 00 00` / `Transparency(VocalMode)`             | `01 50 00 00 00 00 00` / `NoiseCanceling(Transportation)`                    |
| A3959     | `00 55 00 00 01 ff 01` / `MultiScene(A3959MultiScene::Indoor)` | `01 55 01 00 01 ff 01` / `NoiseCanceling(A3959NoiseCancelingMode::Adaptive)` |
| A3952     | `02 30 00 00 01 01` / `Transparency(VocalMode)`                | `01 30 00 00 01 01` / `ManualNoiseCanceling(2)`                              |

В каждом семействе есть оба случая: встреча, найденная при расширении прямого
фронта, и встреча, найденная при расширении обратного фронта. Это закреплено
golden-байтами, поэтому объединение обхода не должно менять, какой фронт
расширяется или какое направление даёт точку встречи.

### 3.3. Отсутствие изменений и неизвестные байты

- **Нет изменений.** Все пять планировщиков возвращают пустой список (`Ok(vec![])`),
  если запрошенное значение уже совпадает; кадр не строится. Это проверено и на
  валидном блоке, и на блоке с неизвестным соседним байтом.
- **Порядок проверки.** A3947, A3955, A3959 и A3952 при совпадении значения
  возвращают пустой список до проверки неизвестных байт (A3952 — через ранний
  `submode_matches`). A3957 проверяет блок первым: запрос
  `ManualNoiseCanceling(5)` при неизвестном transparency `07` возвращает
  `Err(UnknownSoundModeField("transparency mode"))`, хотя manual уже равен 5.
- **Неизвестный байт, который план не переписывает, сохраняется.** A3947:
  transparency `07` в `00 20 07 00 01 01 03` при `ManualNoiseCanceling(2)`.
  A3955: transparency `07` в `00 21 07 00 01 ff 01`. A3959: packed `0x75`
  (manual 7) в `00 75 00 01 01 ff 01` при `NoiseCanceling(Adaptive)`.
- **Отказ при неизвестном байте, который план должен переписать.** A3947:
  noise-canceling `09` → `UnknownSoundModeField("noise canceling mode")` для
  `ManualNoiseCanceling(2)` и `EnvironmentDetection(false)`. A3955: `09` →
  `UnknownSoundModeField("noise canceling mode")` для `ManualNoiseCanceling(2)`.
  A3957: transparency `07` → `"transparency mode"`, manual strength `00` →
  `"manual noise canceling strength"`. A3952: adaptive nibble `7` в `0x37` →
  `"adaptive noise canceling"`. A3959 unit-тест: сырой noise `09` →
  `"noise canceling mode"`, сырой ambient `03` → `"ambient sound mode"`.

## 4. Что обязан сохранить R3b

1. Не менять порядок полей, детей, значений в `MIGRATION_REQUIREMENTS`,
   `MIGRATION_CHILDREN`/`A3952_MIGRATION_*`; не сортировать и не нормализовать
   требования при выносе обхода. `interesting_reachable_nodes` обходит корни в
   порядке индексов, детей рекурсивно в порядке объявления и добавляет
   `(index, value)` в `reachable` до рекурсии, с дедупликацией по паре index/value.
2. Сохранить оба вызова `bfs_bidirectional`:
   `|current| migration_successors(current, &to)` и
   `|current| migration_successors(current, &from)` (не путать направления и не
   заменять на отдельный граф предшественников). `path.remove(0)` и преобразование
   в `controls()` остаются как есть; пустой запрос до BFS возвращает `Ok(vec![])`.
3. Сохранить порядок выбора при равной длине: A3947/A3955/A3957/A3952 идут через
   ambient 1, A3959 — через ambient 0; это проверяют golden-тесты `a*_scheduler_*`.
   При общем помощнике семейства должны передавать свои `MigrationState`,
   требования, детей и функцию одного изменения поля.
4. Сохранить различия валидации и тексты ошибок из §2–3.3: отложенную проверку
   только изменённых не-запрошенных полей с `FIELD_PRESERVED` у A3947/A3955/A3959,
   немедленную проверку всего блока у A3957, ранний `submode_matches` и полную
   проверку изменяющего блока у A3952. Нельзя вводить общую нормализацию неизвестных
   байтов: неизменённые неизвестные байты должны переноситься побайтово, а
   переписываемые — давать `UnknownSoundModeField` с прежним именем поля.
5. Не менять публичные сигнатуры и возвращаемые типы (`Vec<[u8; 7]>` у A3947/A3955/
   A3957/A3959 и `Vec<[u8; 6]>` у A3952), не затрагивать одношаговую ветку
   `SubmodeLayout::Single` для A3936/A3968 и отдельный `a3953::wind_noise_write`.
6. `docs/dedup-baseline.md` остаётся без изменений; строку плана после R3b обновляет
   lead.

## 5. Проверка мутацией

Временные правки не закоммичены, после каждой проверки файл восстановлен из копии;
итоговый `git diff` снова содержит только тесты.

- В `a3947.rs` перестановка первых двух детей ambient
  (`TRANSPARENCY, NOISE_CANCELING` → `NOISE_CANCELING, TRANSPARENCY`) роняет
  `a3947_scheduler_pins_search_directions_ties_and_refusals`: фактический путь идёт
  через ambient 0 (`00 50 01 00 01 01 03` → `00 50 01 00 00 01 01 03` → …), ожидание —
  через ambient 1, как в golden выше.
- В `a3959.rs` одной перестановки детей `[NOISE_CANCELING, WIND]` недостаточно:
  оба порядка всё ещё кладут ambient 0 первым из-за `[0, 1]` в требовании wind.
  Совместная замена порядка детей на `[WIND, NOISE_CANCELING]` и значений требования
  на `&[1, 0]` роняет `a3959_scheduler_pins_search_directions_ties_and_refusals`:
  фактический путь идёт через ambient 1, ожидание — через ambient 0. Это фиксирует,
  что для A3959 важны оба порядка, а не только порядок детей.

## 6. Метрики

`python scripts/dedup_metrics.py --over 1500` на базе (архив `b9f07ac`) и после:

| Показатель                       | База       | После      | Δ            |
| -------------------------------- | ---------- | ---------- | ------------ |
| product-строк всего              | 104 167    | 104 167    | 0            |
| product-строк `core/crates`      | 30 280     | 30 280     | 0            |
| physical-строк всего             | 206 254    | 206 720    | +466         |
| physical-строк `core/crates`     | 96 431     | 96 897     | +466         |
| source / product / test файлы    | 711/639/72 | 712/639/73 | +1 test-файл |
| product-файлов больше 1500 строк | 0          | 0          | 0            |

Product-строки не изменились: новый интеграционный файл и `#[cfg(test)]`-модуль в
`a3959.rs` счётчик относит к тестовым строкам. `docs/dedup-baseline.md` не менялся;
этот отчёт в подсчёт не входит.

## 7. Гейт

Логи гейта лежат вне репозитория в `D:\OpenSCL4-target\r3-bfs-tests\*.log`; сводка —
в `gate-rust-summary.txt`.

| Команда                                                                                                                                        | Результат                                         |
| ---------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------- |
| `cargo test --locked -p openscl4-models -p openscl4-session -p openscl4-transport-mock`                                                        | OK: 64 цели, 1 451 passed, 0 failed               |
| `cargo test --locked -p openscl4-models --no-default-features`                                                                                 | OK: 22 цели, 596 passed, 0 failed                 |
| `cargo test --locked -p openscl4-protocol --test conformance`                                                                                  | OK: 1 passed, 0 failed                            |
| `cargo test --locked -p openscl4-diagnostics`                                                                                                  | OK: 37 passed, 0 failed                           |
| `cargo clippy --locked -p openscl4-models -p openscl4-session -p openscl4-transport-mock -p openscl4-diagnostics --all-targets -- -D warnings` | OK, предупреждений нет                            |
| `cargo fmt --all --check`                                                                                                                      | OK                                                |
| `python -m unittest discover -s scripts/tests`                                                                                                 | OK: 113 тестов                                    |
| `python scripts/model_parity_surfaces.py --check`                                                                                              | `model parity surface gate: green`                |
| `cargo build --locked -p openscq30-desktop --bin openscl4`                                                                                     | OK                                                |
| `python scripts/dedup_metrics.py --over 1500`                                                                                                  | OK, product-строки те же, файлов > 1500 строк нет |

Новых падений нет. Сравнение с базой: 1 445 → 1 451 passed в первом прогоне
(+5 интеграционных и +1 unit), 590 → 596 в `--no-default-features`; число целей
выросло на одну за счёт нового интеграционного теста.
