# Baseline дедупликации

**Ревизия:** `5f6984dbc17bfb1f756501742aab9f20b207a081` (`origin/master` после волны 4; база плана — `d7f9eb8e4`).
**Ветка:** `codex/dedup-baseline`, worktree `D:\OpenSCL4-wt\dedup-baseline`, `CARGO_TARGET_DIR=D:\OpenSCL4-target\dedup-baseline`.
**Дата прогона:** 2026-12-11, 17:39–17:55 MSK (14:39–14:55 UTC).
**Содержание:** baseline фиксирует числа и зелёный гейт до изменений. Product-код, UI и API в этом PR не менялись; код не удалялся; UIA не запускался.

Сверка ведётся с редакцией плана «План: дедупликация и удаление мёртвого кода (выживающий срез)» от 2026-12-11 (база `d7f9eb8e4`). В коммит baseline сам план не входит.

## 1. Окружение и гейт

| Инструмент | Версия                                                                                        |
| ---------- | --------------------------------------------------------------------------------------------- |
| Windows    | Windows 11 Pro 10.0.26300                                                                     |
| rustc      | 1.99.1 (58cf8f9c3 2026-10-13, host `x86_64-pc-windows-msvc`; закреплён `rust-toolchain.toml`) |
| cargo      | 1.99.1                                                                                        |
| rustfmt    | 1.10.0-stable (58cf8f9c35 2026-10-13)                                                         |
| clippy     | 0.1.99 (58cf8f9c35 2026-10-13)                                                                |
| Python     | 3.11.15                                                                                       |
| Prettier   | 3.9.10 (тот же пин, что в CI)                                                                 |
| git        | 2.55.0.windows.5                                                                              |

`CARGO_TARGET_DIR` создан заново, поэтому первый Rust-прогон был холодным: 15 мин 23 с на все команды гейта. Имена пакетов подтверждены `cargo metadata --locked --no-deps`: `openscl4-models` и `openscl4-session` существуют. Тесты — только заявленный объём (`openscq30-lib`, `openscq30-desktop`, `openscl4-models`, `openscl4-session`); более широкий набор CI (`transport`, `protocol`, `diagnostics`, `cli`, `android`) в baseline не входит.

| Команда                                                                                                         | Результат                                                                                 | Время      |
| --------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------- | ---------- |
| `cargo fmt --all --check`                                                                                       | OK, замечаний нет                                                                         | 8 с        |
| `cargo clippy --locked -p openscq30-lib -p openscq30-desktop -p openscq30-android --all-targets -- -D warnings` | OK, предупреждений нет                                                                    | 3 мин 08 с |
| `cargo test --locked -p openscq30-lib -p openscq30-desktop`                                                     | OK: 11 тестовых целей, 853 passed, 0 failed, 2 ignored (doctests)                         | 7 мин 41 с |
| `cargo test --locked -p openscl4-models -p openscl4-session`                                                    | OK: 55 тестовых целей, 1 359 passed, 0 failed                                             | 1 мин 05 с |
| `python -m unittest discover -s scripts/tests -v`                                                               | OK: 73 теста (64 на базе + 9 тестов счётчика)                                             | 4 с        |
| `cargo build --locked -p openscq30-desktop --bin openscl4`                                                      | OK: `target/debug/openscl4.exe`, 112,7 MiB                                                | 3 мин 21 с |
| `prettier --check` для `docs/*.md`                                                                              | OK (проверено на LF-копиях: рабочее дерево Windows использует CRLF через `core.autocrlf`) | —          |

Блокеров нет: весь гейт зелёный, падений и флаки-тестов не было.

## 2. Метрика

Счётчик — `scripts/dedup_metrics.py`; он же источник чисел ниже. Product-строка — физическая строка product-файла, поэтому пустые строки и комментарии внутри product-кода считаются (как в оценках плана). Тестовый код считается отдельно и в product не входит:

- файл под каталогом `tests/` — интеграционный тест, исключается целиком;
- `mod name;`, объявленный под `#[cfg(test)]`, — тестовый модуль, его файл исключается целиком;
- элемент с атрибутом ровно `#[cfg(test)]` исключается вместе со строками, которые занимает, включая строку атрибута. Условные атрибуты вида `#[cfg(any(target_os = "linux", test))]` — product-код на платформе, которую называют, поэтому тестовым считается только голый `#[cfg(test)]`.

Считаются `.rs` в `core/crates`, `lib`, `desktop/src/pilot` и `.slint` в `desktop/ui`.

**Проверка метода на базе плана.** Тот же скрипт на дереве `d7f9eb8e4` (`run-pilot`) воспроизводит числа плана: `core/crates` — 29 793 product-строк, `desktop/ui` — 8 542, `lib/src` — 64 019 физических строк, `transports/mock/src/virtual_device.rs` — 4 499. Это и есть сверка методики: числа плана получены той же границей «product против тестов».

| Область             |  Файлов | Product-файлов | Тестовых файлов | Product-строк | Физических строк | Доля тестов | Максимальный product-файл                 |
| ------------------- | ------: | -------------: | --------------: | ------------: | ---------------: | ----------: | ----------------------------------------- |
| `core/crates`       |     112 |             49 |              63 |        29 793 |           93 945 |      68,3 % | `core/crates/models/src/lib.rs` — 8 110   |
| `lib`               |     520 |            517 |               3 |        49 940 |           64 481 |      22,6 % | `lib/src/client/catalog.rs` — 2 784       |
| `desktop/src/pilot` |      22 |             21 |               1 |        14 868 |           32 672 |      54,5 % | `desktop/src/pilot/app_wiring.rs` — 2 701 |
| `desktop/ui`        |      24 |             24 |               0 |         8 532 |            8 532 |         0 % | `desktop/ui/pilot.slint` — 1 185          |
| **Итого**           | **678** |        **611** |          **67** |   **103 133** |      **199 630** |  **48,3 %** | —                                         |

Три крупнейших product-файла по областям:

| Область             |                         1 |                                        2 |                                                   3 |
| ------------------- | ------------------------: | ---------------------------------------: | --------------------------------------------------: |
| `core/crates`       | `models/src/lib.rs` 8 110 |           `session/src/machine.rs` 3 725 |                      `session/src/command.rs` 2 830 |
| `lib`               | `client/catalog.rs` 2 784 | `devices/soundcore/common/device.rs` 909 | `devices/soundcore/common/modules/equalizer.rs` 844 |
| `desktop/src/pilot` |     `app_wiring.rs` 2 701 |                  `app_settings.rs` 2 032 |                              `app_library.rs` 1 097 |
| `desktop/ui`        |       `pilot.slint` 1 185 |              `pages/equalizer.slint` 888 |                          `pages/overview.slint` 699 |

Порог плана в 1 500 product-строк нарушают 6 файлов: `core/crates/models/src/lib.rs` (8 110), `session/src/machine.rs` (3 725), `session/src/command.rs` (2 830), `lib/src/client/catalog.rs` (2 784), `desktop/src/pilot/app_wiring.rs` (2 701), `desktop/src/pilot/app_settings.rs` (2 032). Вне четырёх областей тот же счётчик даёт `transports/mock/src/virtual_device.rs` — 4 499, как в плане.

## 3. Паритет: гейт не построен

Факты на ревизии baseline:

- `docs/model-parity-1.2.json` — 11 000 строк, 40 моделей, 477 записей `coreCoverage` (422 со ссылкой на тест, 213 с полем `missing`), 180 `operationVariants`, 103 `moduleOperations`, 8 значений `result`. Виды доказательства: `protocolFixture` 300, `legacyFixture` 128, `legacy` 19, `captureReplay` 17, `acknowledgement` 13.
- Измерения бэкенда и поверхности в матрице нет: ключей `backend`, `surface`, `desktop`, `android`, `cli` в JSON нет. Подстрока `cli` встречается только в значениях (слово `client`, имена тестов AeroClip) и один раз как путь-цитата `cli/tests/pilot_a3954.rs`, но не как измерение поверхности. Записи «модель × возможность × поверхность» отсутствуют, поэтому «зелёная матрица по 40 моделям и двум поверхностям» из критерия выхода плана не может быть посчитана.
- `demoSettings` — единственный по-модельный список возможностей (information/controls/actions) — заполнен у всех 40 моделей, но `scripts/tests/test_model_parity.py` его не читает (0 упоминаний).
- `test_model_parity.py` проверяет целостность цитат, а не покрытие: `assert_source_exists` — это `source.is_file()` плюс проверка подстроки, если в ссылке есть `::` (строки 20–25; 10 вызовов). У `legacyDriver` символ не указан ни у одной модели, поэтому для него проверяется только существование файла (строка 48). В основном обходе `coreCoverage` необязателен (`model.get("coreCoverage", [])`, строка 81), но два отдельных теста индексируют `model["coreCoverage"]` напрямую (строки 108 и 799). Тест не сравнивает набор возможностей legacy-драйвера с ядром и не читает список принятых исключений, поэтому возможность, которая есть в legacy-драйвере и отсутствует в ядре, проходит молча.

**Вывод baseline: parity-гейт не построен.** Для него остаётся:

1. добавить в матрицу измерение поверхности и бэкенда: desktop (legacy ↔ `--desktop-pilot`) и CLI; Android исключён письменно (план, Q14);
2. написать сравнивающий тест «модель × возможность × поверхность» с обязательным свидетельством с обеих сторон;
3. вынести принятые исключения в markdown (по плану §2: 17 приняты, 10 пробелов, 10 неопределённых) — тест этого решить не может;
4. получить зелёную матрицу 40 моделей × 2 поверхности и один UIA-прогон EN/RU на виртуальном A3954. UIA в baseline не запускался: evidence волны 4 уже есть.

### Обновление Phase 0.2: гейт паритета построен

Гейт из пунктов 1–3 выше добавлен отдельным PR (Phase 0.2, `Refs #312`); baseline-факты этого
раздела остаются историческими для ревизии `5f6984dbc`. Гейт — это
[`dedup-parity-gate.md`](dedup-parity-gate.md) с матрицей
[`model-parity-surfaces.json`](model-parity-surfaces.json) и реестром
[`model-parity-exceptions.md`](model-parity-exceptions.md). На снимке `682dde797` `--check` красный
честно: 3403 строки (40 моделей × 3 поверхности + 5 прикладных возможностей), из них 1494
`verified`, 126 `exception`, 113 `missing`, 1670 `unknown`; готовность 47,6 %. Android исключён
письменно в JSON и в документе гейта; UIA EN/RU остаётся отдельным критерием выхода. Пункт 4
закрывается parity-работой R1–R8/Ф0, а не baseline-PR.

### Обновление Phase 0.2: первая модель заполнена

Следующий PR (`parity-fill-a3954`, база `bbcd022e8`, `Refs #312`) заполнил A3954 по уже
существующим `test:`/`run:` доказательствам: 56 клеток (18 на `desktop-pilot`, 38 на `cli`),
0 новых исключений, 0 изменённых `missing`. Готовность гейта выросла до 1676 / 3403 = 49,3 %
(1550 `verified`, 126 `exception`, 113 `missing`, 1614 `unknown`). Методика, доказательства и
оставшиеся 11 `unknown` — в [`model-parity-fill-a3954.md`](model-parity-fill-a3954.md); текущие
числа по поверхностям — в [`dedup-parity-gate.md`](dedup-parity-gate.md) §8. `--check` остаётся
красным: гейт закрывает заполнение всех 40 моделей, а не один пример.

### Обновление Phase 0.2: batch 2 из восьми моделей заполнен

Следующий PR (`parity-fill-batch2`, база `029fab46f` после A3954, `Refs #312`) заполнил восемь
single-state моделей — A3004, A3005, A3033, A3027, A3028, A3029, A3030 и A3116 — существующими
`test:`/`run:` доказательствами и test-only тестами (продукт не менялся): **94 клетки** (46 на
`desktop-pilot`, 48 на `cli`), 0 новых исключений, 0 изменённых `missing`. Готовность гейта
выросла до 1770 / 3403 = **52,0 %** (1644 `verified`, 126 `exception`, 113 `missing`, 1520
`unknown`); по поверхностям `desktop-pilot` 259/62/62/753, `cli` 251/51/62/767. Методика,
доказательства, оставшиеся 35 клеток и то, что требует продукта/владельца, — в
[`model-parity-fill-batch2.md`](model-parity-fill-batch2.md). `--check` остаётся красным (1633
блокирующих строки) до заполнения остальных моделей.

### Обновление Phase 0.2: batch 3 из семи моделей заполнен

Следующий PR (`parity-fill-batch3`, база `074510ccd` после batch 2, `Refs #312`) заполнил семь
моделей трёх семейств — separate-identity A3031, A3909, A3926, A3930, dual-state A3944, A3949 и
Sleep A30 D1301 — существующими `test:`/`run:` доказательствами и пятью test-only
характеризационными тестами CLI плюс четырьмя тестами пилота (продукт не менялся):
**171 клетка** (78 на `desktop-pilot`, 93 на `cli`), 0 новых исключений, 0 изменённых `missing`.
Готовность гейта выросла до 1941 / 3403 = **57,0 %** (1815 `verified`, 126 `exception`, 113
`missing`, 1349 `unknown`); по поверхностям `desktop-pilot` 337/62/62/675, `cli` 344/51/62/674.
Методика, доказательства, оставшиеся 49 клеток и то, что требует продукта/владельца, — в
[`model-parity-fill-batch3.md`](model-parity-fill-batch3.md). `--check` остаётся красным (1462
блокирующих строки) до заполнения остальных моделей.

### Обновление Phase 0.2: batch 4 из шести моделей заполнен

Следующий PR (`parity-fill-batch4`, база `78f3ed851` после batch 3, `Refs #312`) заполнил шесть
моделей четырёх семейств — paired A3388 (dualWithPeers), single-with-peers A3040, dual-state
A3948 и A3945, DRC separate-identity A3931 и A3935 — существующими `test:`-доказательствами и
четырьмя test-only характеризационными тестами CLI плюс тремя тестами пилота (продукт не
менялся): **174 клетки** (82 на `desktop-pilot`, 92 на `cli`), 0 новых исключений, 0 изменённых
`missing`. Готовность гейта выросла до 2115 / 3403 = **62,2 %** (1989 `verified`, 126
`exception`, 113 `missing`, 1175 `unknown`); по поверхностям `desktop-pilot` 419/62/62/593,
`cli` 436/51/62/582. Методика, доказательства, оставшиеся 81 клетка и то, что требует
продукта/владельца, — в [`model-parity-fill-batch4.md`](model-parity-fill-batch4.md).
`--check` остаётся красным (1288 блокирующих строк) до заполнения остальных моделей.

### Обновление Phase 0.2: batch 5 из шести моделей заполнен

Следующий PR (`parity-fill-batch5`, база `5229bc741` после batch 4, `Refs #312`) заполнил шесть
моделей трёх семейств — dual-with-peers A3330, A3876 и D1101, separate-identity A3951,
single-with-peers A3035 и A3062 — существующими `test:`-доказательствами и тремя test-only
характеризационными тестами CLI плюс тремя тестами пилота (продукт не менялся): **216 клеток**
(105 на `desktop-pilot`, 111 на `cli`), 0 новых исключений, 0 изменённых `missing`. Готовность
гейта выросла до 2331 / 3403 = **68,5 %** (2205 `verified`, 126 `exception`, 113 `missing`, 959
`unknown`); по поверхностям `desktop-pilot` 524/62/62/488, `cli` 547/51/62/471. Методика,
доказательства, оставшиеся 68 клеток и то, что требует продукта/владельца, — в
[`model-parity-fill-batch5.md`](model-parity-fill-batch5.md). `--check` остаётся красным (1072
блокирующие строки) до заполнения остальных моделей.

### Обновление Phase 0.2: batch 6 из шести моделей заполнен

Следующий PR (`parity-fill-batch6`, база `25c94331f` после batch 5, `Refs #312`) заполнил шесть
моделей двух семейств — dual-state DRC A3933 и A3939, dual-with-peers A3953, A3936, A3968 и
A3959 — существующими `test:`-доказательствами и пятью test-only характеризационными тестами CLI
плюс тремя тестами пилота (продукт не менялся): **288 клеток** (135 на `desktop-pilot`, 153 на
`cli`), 0 новых исключений, 0 изменённых `missing`. Готовность гейта выросла до 2619 / 3403 =
**77,0 %** (2493 `verified`, 126 `exception`, 113 `missing`, 671 `unknown`); по поверхностям
`desktop-pilot` 659/62/62/353, `cli` 700/51/62/318. Методика, доказательства, оставшиеся 74
клетки и то, что требует продукта/владельца, — в
[`model-parity-fill-batch6.md`](model-parity-fill-batch6.md). `--check` остаётся красным (784
блокирующие строки) до заполнения остальных моделей.

### Обновление Phase 0.2: batch 7 из шести моделей заполнен

Следующий PR (`parity-fill-batch7`, база `d63e75b67` после batch 6, `Refs #312`) заполнил шесть
моделей двух семейств — dual-state A3952 (Liberty 3 Pro) и A3947 (Liberty 4 NC), dual-with-peers
A3955 (P40i), A3957 (Liberty 5) и D1202/D1202C (P31i и R60i NC) — существующими
`test:`-доказательствами и пятью test-only характеризационными тестами CLI (четыре модельных и
один семейный для D1202/D1202C) плюс тремя тестами пилота (продукт не менялся): **351 клетка**
(156 на `desktop-pilot`, 195 на `cli`), 0 новых исключений, 0 изменённых `missing`. Готовность
гейта выросла до 2970 / 3403 = **87,3 %** (2844 `verified`, 126 `exception`, 113 `missing`, 320
`unknown`); по поверхностям `desktop-pilot` 815/62/62/197, `cli` 895/51/62/123. Методика,
доказательства, оставшиеся 112 клеток и то, что требует продукта/владельца, — в
[`model-parity-fill-batch7.md`](model-parity-fill-batch7.md). `--check` остаётся красным (433
блокирующие строки) до заполнения остальных моделей.

### Обновление Phase 0.2: wave 1 информации устройства

Первый продуктовый PR паритета (`parity-wave1`, база `3bbed5555` после batch 7,
`Refs #312`/`#372`) не заполнял матрицу существующими тестами, а реализовал информационные
возможности в ядре, каталоге и пилоте: `isCharging` девяти одиночных моделей (17 клеток),
`isChargingLeft`/`isChargingRight` двадцати четырёх парных (96 клеток), `hostDevice` (22 CLI +
27 пилота) и `twsStatus` пилота (27) — **189 клеток** `verified`, 0 новых исключений,
0 изменённых `missing`. Готовность гейта выросла до 3159 / 3403 = **92,8 %** (3033 `verified`,
126 `exception`, 113 `missing`, 131 `unknown`); по поверхностям `desktop-pilot` 926/62/62/86,
`cli` 973/51/62/45. `--check` остаётся красным (244 блокирующие строки вместо 433). Методика,
измеренные значения фикстур, остаток (включая `unknown` вне матрицы у A3909/A3944) и UIA
EN/RU — в [`model-parity-wave1.md`](model-parity-wave1.md).

### Обновление Phase 0.2: wave 2 пресетов эквалайзера

Второй продуктовый PR паритета (`parity-wave2-presets`, база `511e0094f` после wave 1,
`Refs #312`/`#372`) перенёс таблицы фабричных пресетов из легаси-регистраций в модульное ядро
(`core/crates/models/src/presets.rs`), подключил `presetEqualizerProfile` в общий каталог и пилот
для всех 39 моделей с таблицей и доказал происхождение данных тестом паритета с легаси-таблицами
запись-в-запись: **72 клетки** `verified` (36 `desktop-pilot` + 36 `cli`), 0 новых исключений,
0 изменённых `unknown`; `missing` уменьшился со 113 до 41. Готовность гейта выросла до 3231 / 3403
= **94,9 %** (3105 `verified`, 126 `exception`, 41 `missing`, 131 `unknown`); по поверхностям
`desktop-pilot` 962/26/62/86, `cli` 1009/15/62/45; `--check` остаётся красным (172 блокирующие
строки вместо 244). A3909 на пилоте остаётся `unknown`: захваченная пара сообщает наушники как не
соединённые между собой, поэтому страница применяет правило one-earbud; имена пресетов при этом
уже в ядре и подтверждены CLI. Методика, семейные таблицы, честные границы записи (у A3936/A3952/
A3968 responder не применяет кривую, тест фиксирует типизированный `unconfirmed`) и проверки — в
[`model-parity-wave2-presets.md`](model-parity-wave2-presets.md).

### Обновление Phase 0.2: parity/surface-гейт закрыт

После wave 3 (126 клеток; `--check` красный на 46 строках) и записи двух групп исключений
владельца #372 (2026-12-13: `EXC-008` — 24 кнопки A3931/A3935, `EXC-009` — 4 `autoPowerOff`
A3028/A3029) оставалось 18 блокирующих строк. Owner decision в #372 (2026-12-13) принял их как
technical/capture exceptions шестью записями с точным scope: `EXC-010` — захват A3909 (4),
`EXC-011` — под-режимы A3951 (6), `EXC-012` — `airplaneMode`/`windNoiseSuppression` A3954 (4),
`EXC-013` — `noiseCanceling` D1301 (1), `EXC-014` — пользовательская кривая A3116 (2),
`EXC-015` — карточки Comfort/Power пилота (1). Реестр использует 15 исключений; объявленные
scope используются строками, unused/stale записей нет.

Итог: **3403 / 3403 = 100,0 %** `verified` + `exception` (3231 `verified`, 172 `exception`,
0 `missing`, 0 `unknown`); по поверхностям `release-desktop` 1134/0/2/0, `desktop-pilot`
1048/0/88/0, `cli` 1049/0/82/0. `--check` — **exit 0**, `--report` — 0 блокирующих строк.
`--check` добавлен обязательным fail-closed шагом в `.github/workflows/lint.yml` (job
`documentation`, после advisory-`--report`); product-код, product-тесты и UIA не менялись.
Гейт закрыт, дедупликация R1–R8/Ф0 разблокирована решением #372; UIA EN/RU на виртуальном A3954
остаётся отдельным критерием. Подробности и числа — в
[`dedup-parity-gate.md`](dedup-parity-gate.md) §8.

## 4. Расхождения с исходным планом

План писался на `d7f9eb8e4` (волна 3); baseline — на `5f6984dbc` (волна 4: правки UI/пилота из #354/#355/#358). Между базами `core/crates` и `lib` не менялись, поэтому их числа совпадают; `desktop/ui` уменьшился на 10 строк, `desktop/src/pilot` вырос на 39 product-строк.

| Метрика                                    |                                                                      План | На базе плана `d7f9eb8e4` |                                                                                                                                              На baseline `5f6984dbc` | Комментарий                                                                                                                                                                                                                                   |
| ------------------------------------------ | ------------------------------------------------------------------------: | ------------------------: | -------------------------------------------------------------------------------------------------------------------------------------------------------------------: | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `core/crates`, product                     |                                                                    29 793 |                    29 793 |                                                                                                                                                               29 793 | совпадает                                                                                                                                                                                                                                     |
| `lib`, product                             |                            не публикуется (64 019 total; ≈9 615 после Ф0) |                    49 940 |                                                                                                                                                               49 940 | 64 019 — физические строки `lib/src`, тесты включены; тем же счётчиком проверено. Product-числа текущего `lib` план не даёт; Ф0 в baseline не входит                                                                                          |
| `desktop/src/pilot`, product               |                                                                   ≈11 465 |                    14 829 |                                                                                                                                                               14 868 | 11 465 — оценка после снятия стенда (Ф3), а не текущий product: 14 829 − 3 243 (product-модули стенда: `audio.rs` 971, `settings.rs` 891, `mod.rs` 1 010, `connection.rs` 133, `diagnostics.rs` 238) = 11 586; остаток 121 не воспроизводится |
| `desktop/ui`                               |                                                                     8 542 |                     8 542 |                                                                                                                                                                8 532 | −10 строк от волны 4                                                                                                                                                                                                                          |
| `models/src/lib.rs`                        |                                                                     8 110 |                     8 110 |                                                                                                                                                                8 110 | совпадает                                                                                                                                                                                                                                     |
| `session/src/machine.rs`                   |                                                                     3 725 |                     3 725 |                                                                                                                                                                3 725 | совпадает                                                                                                                                                                                                                                     |
| `session/src/command.rs`                   |                                                                     2 830 |                     2 830 |                                                                                                                                                                2 830 | совпадает                                                                                                                                                                                                                                     |
| `pilot/app_wiring.rs`                      |                                                                     2 684 |                     2 684 |                                                                                                                                                                2 701 | +17 от волны 4                                                                                                                                                                                                                                |
| `pilot/app_settings.rs`                    |                                                                     2 024 |                     2 024 |                                                                                                                                                                2 032 | +8 от волны 4                                                                                                                                                                                                                                 |
| `virtual_device.rs` (вне четырёх областей) |                                                                     4 499 |                     4 499 |                                                                                                                                                                4 499 | совпадает                                                                                                                                                                                                                                     |
| Виды доказательства `coreCoverage`         |                                                     4 вида: 300/128/17/13 |                         — |                                                                                                                                  5 видов: + `legacy` ×19 (всего 477) | план опустил `legacy` ×19; в `model-parity-1.2-acceptance.md` вид учтён                                                                                                                                                                       |
| Файлы выше порога 1 500                    | 4 в `core`/пилоте + «рядом» `app_settings` 2 024 и `virtual_device` 4 499 |                         — | **6** в четырёх областях: 3 в `core` (`lib.rs` 8 110, `machine.rs` 3 725, `command.rs` 2 830) + `catalog.rs` 2 784 + `app_wiring.rs` 2 701 + `app_settings.rs` 2 032 | `catalog.rs` план не называет; `app_settings.rs` назван «рядом», на baseline он выше порога; `virtual_device` 4 499 — вне четырёх областей                                                                                                    |

Отдельно: редакция плана не закоммичена в `master` и отсутствует в worktree baseline (найдена только как untracked-файл в главном checkout `D:\Projects\OpenSCL4`), поэтому сверка идёт с переданной редакцией; сам план в PR baseline не включён.

## 5. Воспроизведение

```sh
# Product-строки и файлы (числа раздела 2)
python scripts/dedup_metrics.py
python scripts/dedup_metrics.py --json

# Методика счётчика
python -m unittest scripts.tests.test_dedup_metrics -v

# Parity/surface-гейт Phase 0.2 (см. dedup-parity-gate.md)
python scripts/model_parity_surfaces.py --report
python -m unittest scripts.tests.test_model_parity_surfaces -v
# fail-closed гейт: exit 0 (матрица закрыта)
python scripts/model_parity_surfaces.py --check

# Гейт (CARGO_TARGET_DIR — любой чистый каталог)
cargo fmt --all --check
cargo clippy --locked -p openscq30-lib -p openscq30-desktop -p openscq30-android --all-targets -- -D warnings
cargo test --locked -p openscq30-lib -p openscq30-desktop
cargo test --locked -p openscl4-models -p openscl4-session
python -m unittest discover -s scripts/tests -v
cargo build --locked -p openscq30-desktop --bin openscl4
```

Сверка с планом: `python scripts/dedup_metrics.py --root <дерево на d7f9eb8e4>`; получаются 29 793 для `core/crates` и 8 542 для `desktop/ui`.

## 6. Ф1: первый структурный split `models/src/lib.rs`

Первый PR фазы Ф1 плана дедупликации («разрезать god-файлы», `Refs #312`): чистый структурный
раскол `core/crates/models/src/lib.rs` без изменения поведения, публичного API и данных. Ветка
`codex/phase2-models-split`, worktree `D:\OpenSCL4-wt\phase2-models-split`, база `45a3ba7d0`
(`origin/master` после закрытия parity-гейта), `CARGO_TARGET_DIR=D:\OpenSCL4-target\phase2-models-split`.

Выбран один связный блок из §Ф1 плана — «константы A3954» (`:384-481`, 98 строк на ревизии
плана): измеренная раскладка состояния A3954 (`A3954_STATE_LENGTH`, `A3954_SOUND_MODE`,
`A3954_HEAR_ID_*`, `A3954_CASE_*`, `A3954_EQUALIZER_*`, `A3954_BUTTONS*`, `A3954_SPATIAL_AUDIO`,
…) и команды записи его настроек (`CASE_FEATURES_COMMAND`, `CASE_LANGUAGE_COMMAND`,
`SOUND_LEAK_COMPENSATION_COMMAND`, `EASY_CHAT_COMMAND`). На этой базе блок занимает строки
381–477 (97 строк): 32 публичные и 12 внутренних констант.

Блок дословно перенесён в приватный модуль
[`core/crates/models/src/a3954_constants.rs`](../core/crates/models/src/a3954_constants.rs);
корень crate объявляет `mod a3954_constants;`, реэкспортирует 32 публичные константы через
`pub use` и импортирует 12 внутренних обычным `use`. Публичные пути
`openscl4_models::A3954_*` не изменились, внутренние константы остались видимыми в crate, но
не публичными: 12 строк получили `pub` в приватном модуле только ради импорта из корня.
Типы, значения, атрибуты и doc-комментарии перенесённых строк не менялись; `SettingId`, его
хеши и сериализация не затронуты.

| Метрика                                                     |                        До |                     После |
| ----------------------------------------------------------- | ------------------------: | ------------------------: |
| `core/crates/models/src/lib.rs`, product-строки             |                     8 297 |                     8 219 |
| `core/crates/models/src/lib.rs`, физические строки          |                     9 588 |                     9 510 |
| `core/crates/models/src/a3954_constants.rs`, product-строки |                         — |                       102 |
| `core/crates`, product-строки                               |                    31 438 |                    31 462 |
| `core/crates`, product-файлов / исходных файлов             |                  50 / 116 |                  51 / 117 |
| Максимальный product-файл                                   | `models/src/lib.rs` 8 297 | `models/src/lib.rs` 8 219 |

Числа — `python scripts/dedup_metrics.py`. `lib.rs` уменьшился на 78 строк (97 перенесённых +
1 разделитель − 20 строк `mod`/`use`); product-строки `core/crates` выросли на 24 = 5 строк шапки
нового модуля (doc, `use` и разделители) + 20 строк `mod`/`pub use`/`use` в корне − 1 удалённый
разделитель, а не новый код. Порог 1 500 product-строк `lib.rs` пока превышает (8 219): сплит
рассчитан на несколько PR.

Гейт на ветке (все шаги зелёные, логи в worktree-каталоге `D:\OpenSCL4-target\phase2-models-split`):

- `cargo fmt --all --check` — exit 0; `cargo test --locked -p openscl4-models -p openscl4-session`
  — **1 391 passed, 0 failed**, ровно столько же тестов, сколько перечислено на базе до
  изменения (1 391); `cargo test --locked -p openscl4-models -p openscl4-session -p
openscl4-transport-mock` — exit 0 (пути перенесённых констант резолвятся из другого crate);
- `cargo test --locked -p openscq30-lib -p openscq30-desktop` — **891 passed, 0 failed,
  2 ignored** (doctests);
- `cargo clippy --locked -p openscq30-lib -p openscq30-desktop -p openscq30-android
--all-targets -- -D warnings` — 0 предупреждений; `cargo clippy --locked -p openscl4-models
--all-targets -- -D warnings` — 0 предупреждений;
- `cargo build --locked -p openscq30-desktop --bin openscl4` — exit 0;
- `python -m unittest discover -s scripts/tests -v` — **113 тестов**, exit 0;
- `python scripts/model_parity_surfaces.py --check` — **green**, exit 0: матрица и реестр
  исключений не менялись;
- `prettier --check --end-of-line auto README.md README.ru.md CHANGELOG.md docs/*.md
tools/soundcore-device-faker/README.md desktop/ui/*.md .agents/skills/*/SKILL.md` — OK.

Неизменность доказана поимённо: удалённые из `lib.rs` строки побайтово равны строкам нового
модуля (кроме `pub` у 12 внутренних констант), из `lib.rs` не удалено ничего другого, все 32
перенесённые публичные константы перечислены в реэкспорте корня, а набор `pub const` корня
до/после — 86 = 54 прямых + 32 реэкспортированных; новых публичных имён нет.
`git diff --color-moved` распознаёт 85 из 97 строк как перенесённые; остальные 12 отличаются
только добавленным `pub` у внутренних констант, логика в diff не меняется.

Следующий split по §Ф1 — блок констант команд записи и таблиц действий кнопок
(`*_COMMAND`, `*_ACTIONS`, строки 217–379, ≈162 строки) в
`core/crates/models/src/commands.rs` тем же паттерном (`mod` + `pub use`). После них — `enum
ModelDriver` и типы значений; `impl ModelDriver` (≈2 100 строк) и `DeviceState` с impl
переносятся последними, когда таблицы и константы уже вынесены.

## 7. Ф1: второй структурный split `models/src/lib.rs` → `commands.rs`

Второй PR фазы Ф1 плана дедупликации («разрезать god-файлы», `Refs #312`), продолжение §6: чистый
структурный раскол `core/crates/models/src/lib.rs` без изменения поведения, публичного API и
данных. Ветка `codex/phase2-commands-split`, worktree `D:\OpenSCL4-wt\phase2-commands-split`, база
`457e4ee0` (`origin/master` после первого split), `CARGO_TARGET_DIR=D:\OpenSCL4-target\phase2-commands-split`.

Выбран следующий связный блок из §Ф1 плана — константы команд и таблицы действий кнопок (его §6
называл следующим кандидатом по ревизии плана: «строки 217–379, ≈162 строки»). На базе этого PR
блок занимает строки 237–405 (169 строк): 48 публичных констант — пробы чтения
(`IDENTITY_COMMAND`, `STATE_COMMAND`, `LDAC_STATE_COMMAND`), все `*_COMMAND` записи настроек,
`DISABLED_ACTION` и `BUTTON_COUNT` — и 4 внутренние таблицы действий кнопок
(`A3909_BUTTON_ACTIONS`, `COMMON_BUTTON_ACTIONS`, `COMMON_BUTTON_ACTIONS_WITHOUT_SOUND_MODES`,
`D1202_SINGLE_BUTTON_ACTIONS`). Номера сдвинулись после первого split: блок A3954-констант ушёл из
`lib.rs`, а две команды, которые на ревизии плана стояли после него
(`A3957_SOUND_LEAK_COMPENSATION_COMMAND`, `AMBIENT_SOUND_PROMPT_COMMAND`), теперь примыкают к
блоку команд, поэтому он длиннее плановой оценки на 7 строк.

Блок дословно перенесён в приватный модуль
[`core/crates/models/src/commands.rs`](../core/crates/models/src/commands.rs); корень crate
объявляет `mod commands;`, реэкспортирует 48 публичных констант через `pub use` и импортирует
4 внутренние таблицы обычным `use`. Публичные пути `openscl4_models::*_COMMAND` (а также
`openscl4_models::DISABLED_ACTION` и `openscl4_models::BUTTON_COUNT`) не изменились, внутренние
таблицы остались видимыми в crate, но не публичными: 4 строки получили `pub` в приватном модуле
только ради импорта из корня. Типы, значения, атрибуты и doc-комментарии перенесённых строк не
менялись; `SettingId`, его хеши и сериализация не затронуты.

| Метрика                                              |                        До |                     После |
| ---------------------------------------------------- | ------------------------: | ------------------------: |
| `core/crates/models/src/lib.rs`, product-строки      |                     8 219 |                     8 074 |
| `core/crates/models/src/lib.rs`, физические строки   |                     9 510 |                     9 365 |
| `core/crates/models/src/commands.rs`, product-строки |                         — |                       171 |
| `core/crates`, product-строки                        |                    31 462 |                    31 488 |
| `core/crates`, product-файлов / исходных файлов      |                  51 / 117 |                  52 / 118 |
| Максимальный product-файл                            | `models/src/lib.rs` 8 219 | `models/src/lib.rs` 8 074 |

Числа — `python scripts/dedup_metrics.py`. `lib.rs` уменьшился на 145 строк (169 перенесённых +
1 разделитель − 25 строк `mod`/`pub use`/`use`); product-строки `core/crates` выросли на 26 = 2
строки шапки нового модуля + 25 строк `mod`/`pub use`/`use` в корне − 1 удалённый разделитель, а не
новый код. Порог 1 500 product-строк `lib.rs` пока превышает (8 074): сплит рассчитан на несколько
PR.

Гейт на ветке (все шаги зелёные, логи в `D:\OpenSCL4-target`):

- `cargo fmt --all --check` — exit 0;
- `cargo test --locked -p openscl4-models -p openscl4-session` — **1 391 passed, 0 failed**, ровно
  столько же тестов, сколько на базе до изменения (1 391);
- `cargo test --locked -p openscq30-lib -p openscq30-desktop` — **891 passed, 0 failed, 2 ignored**
  (doctests);
- `cargo clippy --locked -p openscq30-lib -p openscq30-desktop -p openscq30-android
--all-targets -- -D warnings` — 0 предупреждений; `cargo clippy --locked -p openscl4-models
--all-targets -- -D warnings` — 0 предупреждений;
- `cargo build --locked -p openscq30-desktop --bin openscl4` — exit 0;
- `python -m unittest discover -s scripts/tests -v` — **113 тестов**, exit 0;
- `python scripts/model_parity_surfaces.py --check` — **green**, exit 0: матрица и реестр
  исключений не менялись;
- `prettier --check --end-of-line auto README.md README.ru.md CHANGELOG.md docs/*.md
tools/soundcore-device-faker/README.md desktop/ui/*.md .agents/skills/*/SKILL.md` — OK.

Неизменность доказана поимённо: 169 удалённых из `lib.rs` строк блока равны строкам нового модуля
(кроме `pub` у 4 внутренних таблиц), из `lib.rs` не удалено ничего другого, все 48 перенесённых
публичных констант перечислены в реэкспорте корня, набор публичных имён корня до/после — 494 = 494,
новых публичных имён нет. `git diff --color-moved` распознаёт 165 из 169 строк как перенесённые;
остальные 4 отличаются только добавленным `pub` у внутренних таблиц (тот же случай, что 12 строк в
§6). Сверх блока коммит добавляет 2 строки шапки модуля и 25 строк `mod`/`pub use`/`use` в корне и
удаляет один разделитель.

Следующий split по §Ф1 — `enum ModelDriver` (строки 270–352, ≈83 строки) с типами значений;
`impl ModelDriver` (≈2 973 строки) и `DeviceState` с impl переносятся последними, когда таблицы и
константы уже вынесены.

## 8. Ф1: третий структурный split `models/src/lib.rs` → `driver.rs`

Третий PR фазы Ф1 плана дедупликации («разрезать god-файлы», `Refs #312`), продолжение §6 и §7:
чистый структурный раскол `core/crates/models/src/lib.rs` без изменения поведения, публичного API
и данных. Ветка `codex/phase2-driver-split`, worktree `D:\OpenSCL4-wt\phase2-driver-split`, база
`8d92f233` (`origin/master` после второго split), `CARGO_TARGET_DIR=D:\OpenSCL4-target\phase2-driver-split`.

Выбран следующий связный блок из §Ф1 плана — `enum ModelDriver`, который §7 называл следующим
кандидатом («строки 270–352, ≈83 строки»). На этой базе блок занимает строки 268–351 (84 строки):
doc-комментарий, `#[derive(Clone, Copy, Debug, PartialEq, Eq)]` и 40 вариантов перечисления от
`A3004` до `D1301`. В блоке нет логики, данных и вложенных типов, поэтому примыкающие
`WireRequest`/`WireRequests` остаются в корне, а `impl ModelDriver` (строки 270–2376, ≈2 107 строк)
по плану переезжает последним и в этот PR не входит.

Блок дословно перенесён в приватный модуль
[`core/crates/models/src/driver.rs`](../core/crates/models/src/driver.rs); корень crate объявляет
`mod driver;` и реэкспортирует перечисление через `pub use driver::ModelDriver;`. Публичный путь
`openscl4_models::ModelDriver` не изменился, варианты, атрибуты и doc-комментарии перенесённых
строк не менялись; `SettingId`, его хеши и сериализация не затронуты.

| Метрика                                            |                        До |                     После |
| -------------------------------------------------- | ------------------------: | ------------------------: |
| `core/crates/models/src/lib.rs`, product-строки    |                     8 074 |                     7 991 |
| `core/crates/models/src/lib.rs`, физические строки |                     9 365 |                     9 282 |
| `core/crates/models/src/driver.rs`, product-строки |                         — |                        86 |
| `core/crates`, product-строки                      |                    31 488 |                    31 491 |
| `core/crates`, product-файлов / исходных файлов    |                  52 / 118 |                  53 / 119 |
| Максимальный product-файл                          | `models/src/lib.rs` 8 074 | `models/src/lib.rs` 7 991 |

Числа — `python scripts/dedup_metrics.py`. `lib.rs` уменьшился на 83 строки (84 перенесённые + 1
разделитель − 2 строки `mod`/`pub use`); product-строки `core/crates` выросли на 3 = 86 строк нового
модуля (84 перенесённые + 2 строки шапки) − 84 удалённые из `lib.rs` + 2 строки `mod`/`pub use` в
корне − 1 удалённый разделитель, а не новый код. Порог 1 500 product-строк `lib.rs` пока превышает
(7 991): сплит рассчитан на несколько PR.

Гейт на ветке (все шаги зелёные, логи в `D:\OpenSCL4-target\phase2-driver-split\gate`):

- `cargo fmt --all --check` — exit 0;
- `cargo test --locked -p openscl4-models -p openscl4-session` — **1 391 passed, 0 failed**, ровно
  столько же тестов, сколько на базе до изменения (1 391);
- `cargo test --locked -p openscq30-lib -p openscq30-desktop` — **891 passed, 0 failed, 2 ignored**
  (doctests);
- `cargo clippy --locked -p openscl4-models --all-targets -- -D warnings` — 0 предупреждений;
  `cargo clippy --locked -p openscq30-lib -p openscq30-desktop -p openscq30-android --all-targets
-- -D warnings` — 0 предупреждений;
- `cargo build --locked -p openscq30-desktop --bin openscl4` — exit 0;
- `python -m unittest discover -s scripts/tests -v` — **113 тестов**, exit 0;
- `python scripts/model_parity_surfaces.py --check` — **green**, exit 0: матрица и реестр
  исключений не менялись;
- `prettier --check --end-of-line auto README.md README.ru.md CHANGELOG.md docs/*.md
tools/soundcore-device-faker/README.md desktop/ui/*.md .agents/skills/*/SKILL.md` — OK.

Неизменность доказана поимённо: 84 удалённые из `lib.rs` строки блока побайтово равны строкам нового
модуля (перенос без изменения видимости и атрибутов); `lib.rs` точно восстанавливается из базовой
версии удалением блока с разделителем и добавлением `mod driver;` и `pub use driver::ModelDriver;`,
других удалений и добавлений в `lib.rs` нет. Набор публичных имён корня (прямые `pub`-объявления,
395 реэкспортированных имён и два `pub mod`; `pub(crate)` не входит) до/после — 480 = 480, вывод
rustdoc-поверхности крейта совпадает построчно, новых публичных имён нет, все 40 вариантов
перечисления на месте. Счётчик §7, включавший 16 `pub(crate)`-хелперов и не считавший два `pub mod`,
даёт те же 494 = 494. `git diff --color-moved` распознаёт все 85 удалённых строк (84 строки блока и
пустой разделитель) и 85 из 86 строк нового модуля; единственная новая строка — doc-комментарий
модуля. Сверх блока коммит добавляет 2 строки `mod`/`pub use` в корне.

Следующий split по §Ф1 — блок типов значений, который начинается сразу после `impl ModelDriver`:
первым срезом `Capabilities` (строки 2378–2518, ≈141 строка) в отдельный модуль тем же паттерном;
затем остальные типы значений (2520–3239, ≈720 строк) за один-два PR; `impl ModelDriver` (270–2376,
≈2 107 строк) и `DeviceState` с impl (3241–5177, ≈1 937 строк) переносятся последними.

## 9. Ф1: четвёртый структурный split `models/src/lib.rs` → `capabilities.rs`

Четвёртый PR фазы Ф1 плана дедупликации («разрезать god-файлы», `Refs #312`), продолжение §6–§8:
чистый структурный раскол `core/crates/models/src/lib.rs` без изменения поведения, публичного API
и данных. Ветка `codex/phase2-capabilities-split`, worktree `D:\OpenSCL4-wt\phase2-capabilities-split`,
база `2787a4d1b` (`origin/master` после третьего split), `CARGO_TARGET_DIR=D:\OpenSCL4-target\phase2-capabilities-split`.

Выбран следующий блок из §Ф1 плана — `Capabilities`, который §8 называл следующим кандидатом
(«строки 2378–2518, ≈141 строка»). На этой базе блок занимает строки 2378–2518 (141 строка):
doc-комментарий, `#[derive(Clone, Copy, Debug, PartialEq, Eq)]` и структура с 61 публичным полем
`bool`. Логики, данных и вложенных типов в блоке нет, поэтому `impl ModelDriver` (≈2 107 строк),
`DeviceState` с impl и остальные типы значений в этот PR не входят.

Блок дословно перенесён в приватный модуль
[`core/crates/models/src/capabilities.rs`](../core/crates/models/src/capabilities.rs); корень crate
объявляет `mod capabilities;` и реэкспортирует структуру через `pub use capabilities::Capabilities;`.
Публичный путь `openscl4_models::Capabilities` не изменился, поля, атрибуты и doc-комментарии
перенесённых строк не менялись; `SettingId`, его хеши и сериализация не затронуты.

| Метрика                                                  |                        До |                     После |
| -------------------------------------------------------- | ------------------------: | ------------------------: |
| `core/crates/models/src/lib.rs`, product-строки          |                     7 991 |                     7 851 |
| `core/crates/models/src/lib.rs`, физические строки       |                     9 282 |                     9 142 |
| `core/crates/models/src/capabilities.rs`, product-строки |                         — |                       143 |
| `core/crates`, product-строки                            |                    31 491 |                    31 494 |
| `core/crates`, product-файлов / исходных файлов          |                  53 / 119 |                  54 / 120 |
| Максимальный product-файл                                | `models/src/lib.rs` 7 991 | `models/src/lib.rs` 7 851 |

Числа — `python scripts/dedup_metrics.py`. `lib.rs` уменьшился на 140 строк (141 перенесённая + 1
разделитель − 2 строки `mod`/`pub use`); product-строки `core/crates` выросли на 3 = 143 строки нового
модуля (141 перенесённая + 2 строки шапки) + 2 строки `mod`/`pub use` в корне − 142 удалённые из
`lib.rs` (141 блок + 1 разделитель), а не новый код. Порог 1 500 product-строк `lib.rs` пока превышает
(7 851): сплит рассчитан на несколько PR.

Гейт на ветке (все шаги зелёные, логи в `D:\OpenSCL4-target\phase2-capabilities-split\gate`):

- `cargo fmt --all --check` — exit 0;
- `cargo test --locked -p openscl4-models -p openscl4-session` — **1 391 passed, 0 failed**, ровно
  столько же тестов, сколько на базе до изменения (1 391);
- `cargo test --locked -p openscq30-lib -p openscq30-desktop` — **891 passed, 0 failed, 2 ignored**
  (doctests);
- `cargo clippy --locked -p openscl4-models --all-targets -- -D warnings` — 0 предупреждений;
  `cargo clippy --locked -p openscq30-lib -p openscq30-desktop -p openscq30-android --all-targets
-- -D warnings` — 0 предупреждений;
- `cargo build --locked -p openscq30-desktop --bin openscl4` — exit 0;
- `cargo test --locked -p openscl4-transport-mock` — exit 0: путь `openscl4_models::Capabilities`
  резолвится из другого crate;
- `python -m unittest discover -s scripts/tests -v` — **113 тестов**, exit 0;
- `python scripts/model_parity_surfaces.py --check` — **green**, exit 0: матрица и реестр исключений
  не менялись (3403/3403);
- `prettier --check --end-of-line auto README.md README.ru.md CHANGELOG.md docs/*.md
tools/soundcore-device-faker/README.md desktop/ui/*.md .agents/skills/*/SKILL.md` — OK.

Неизменность доказана поимённо: 141 удалённая из `lib.rs` строка блока побайтово равна телу нового
модуля; `lib.rs` точно восстанавливается из базовой версии удалением блока с разделителем и
добавлением `mod capabilities;` (после `mod a3968;`) и `pub use capabilities::Capabilities;` (перед
`pub use commands`), других удалений и добавлений в `lib.rs` нет (3 хунка, −142/+2).
`git diff --color-moved=dimmed-zebra` распознаёт все 141 строку блока с обеих сторон; четыре
нераспознанных добавления — 2 строки шапки нового модуля и 2 строки `mod`/`pub use` в корне, одно
нераспознанное удаление — пустой разделитель. Публичная поверхность сверена по rustdoc, собранному
на базе и на ветке: полный индекс элементов crate `all.html` совпадает побайтово, все 932 общих файла
rustdoc крейта совпадают после нормализации только `Source`-ссылок (файл и диапазон строк),
единственная новая страница — redirect `capabilities/struct.Capabilities.html` на
`../../openscl4_models/struct.Capabilities.html`; страница `struct.Capabilities.html` совпадает с
базовой по модулю `Source`-ссылки. Новых публичных имён нет, публичный путь прежний.

Следующий split по §Ф1 — остальные типы значений, строки 2380–3099 (≈720 строк): первым срезом
`CaseFeatures` … `ColorfulLights` (2380–2706, 327 строк) в отдельный модуль тем же паттерном, затем
второй срез (2708–3099, 392 строки); `DeviceState` с impl (3101–5036, ≈1 936 строк) и
`impl ModelDriver` (272–2378, ≈2 107 строк) переносятся последними.

## 10. Ф1: пятый структурный split `models/src/lib.rs` → `value_types.rs`

Пятый PR фазы Ф1 плана дедупликации («разрезать god-файлы», `Refs #312`), продолжение §6–§9:
чистый структурный раскол `core/crates/models/src/lib.rs` без изменения поведения, публичного API
и данных. Ветка `codex/phase2-values1-split`, worktree `D:\OpenSCL4-wt\phase2-values1-split`, база
`8c6298b3` (`origin/master` после четвёртого split), `CARGO_TARGET_DIR=D:\OpenSCL4-target\phase2-values1-split`.

Выбран следующий блок из §Ф1 плана — первые типы значений, которые §9 называл следующим кандидатом
(«первым срезом `CaseFeatures` … `ColorfulLights` (2380–2706, 327 строк)»). На этой базе блок занимает
строки 2380–2706 (327 строк): 6 публичных структур (`CaseFeatures`, `AirPressure`, `EasyChat`,
`TwsStatus`, `RgbColor`, `ColorfulLights`) и 5 публичных перечислений (`CaseLanguage`,
`EasyChatWaitTime`, `EasyChatSetting`, `HostDevice`, `ColorfulLightsMode`) с их `impl`-блоками,
включая `impl std::fmt::Display for AirPressure`. Поведение методов блока — чистые преобразования
собственных полей; единственная внешняя зависимость — корневой `optional_bool`. `DeviceState` с impl,
`impl ModelDriver` и остальные типы значений в этот PR не входят.

Блок дословно перенесён в приватный модуль
[`core/crates/models/src/value_types.rs`](../core/crates/models/src/value_types.rs); корень crate
объявляет `mod value_types;` и реэкспортирует 11 публичных типов через
`pub use value_types::{AirPressure, CaseFeatures, CaseLanguage, ColorfulLights, ColorfulLightsMode,
EasyChat, EasyChatSetting, EasyChatWaitTime, HostDevice, RgbColor, TwsStatus};`. Публичные пути
`openscl4_models::<Тип>` не изменились; поля, варианты, атрибуты и doc-комментарии перенесённых строк
не менялись, кроме трёх правок, обязательных при переезде:

- 4 приватных хелпера получили `pub(crate)` в приватном модуле, чтобы корень и соседний
  `dual_with_peers.rs` продолжали их вызывать: `CaseFeatures::decode`, `CaseLanguage::decode`,
  `CaseLanguage::wire`, `ColorfulLightsMode::decode`. Публичных имён это не добавляет: модуль
  приватный, а `pub(crate)` в rustdoc не попадает;
- `EasyChat::from_wire` вызывает корневой `optional_bool`, поэтому модуль импортирует
  `use crate::optional_bool;`;
- одна intra-doc ссылка `[DeviceState::tws_connected]` переписана как
  `[DeviceState::tws_connected](crate::DeviceState::tws_connected)`: rustdoc резолвит ссылки
  относительно модуля объявления, а `DeviceState` остаётся в корне. Видимый текст и цель ссылки
  прежние, отрендеренная страница `struct.TwsStatus.html` совпадает с базовой после нормализации
  `Source`-ссылок.

`SettingId`, его хеши и сериализация не затронуты.

| Метрика                                                 |                        До |                     После |
| ------------------------------------------------------- | ------------------------: | ------------------------: |
| `core/crates/models/src/lib.rs`, product-строки         |                     7 851 |                     7 528 |
| `core/crates/models/src/lib.rs`, физические строки      |                     9 142 |                     8 819 |
| `core/crates/models/src/value_types.rs`, product-строки |                         — |                       331 |
| `core/crates`, product-строки                           |                    31 494 |                    31 502 |
| `core/crates`, product-файлов / исходных файлов         |                  54 / 120 |                  55 / 121 |
| Максимальный product-файл                               | `models/src/lib.rs` 7 851 | `models/src/lib.rs` 7 528 |

Числа — `python scripts/dedup_metrics.py`. `lib.rs` уменьшился на 323 строки (327 перенесённых + 1
разделитель − 5 строк `mod`/`pub use`); product-строки `core/crates` выросли на 8 = 331 строка нового
модуля (327 перенесённых + 4 строки шапки: doc, `use crate::optional_bool;` и два разделителя) − 328
удалённых из `lib.rs` + 5 строк `mod`/`pub use` в корне, а не новый код. Порог 1 500 product-строк
`lib.rs` пока превышает (7 528): сплит рассчитан на несколько PR.

Гейт на ветке (все шаги зелёные, логи в `D:\OpenSCL4-target\phase2-values1-split\gate`):

- `cargo fmt --all --check` — exit 0;
- `cargo test --locked -p openscl4-models -p openscl4-session` — **1 391 passed, 0 failed**, ровно
  столько же тестов, сколько на базе до изменения (1 391);
- `cargo test --locked -p openscq30-lib -p openscq30-desktop` — **891 passed, 0 failed, 2 ignored**
  (doctests);
- `cargo clippy --locked -p openscl4-models --all-targets -- -D warnings` — 0 предупреждений;
  `cargo clippy --locked -p openscq30-lib -p openscq30-desktop -p openscq30-android --all-targets
-- -D warnings` — 0 предупреждений;
- `cargo build --locked -p openscq30-desktop --bin openscl4` — exit 0;
- `python -m unittest discover -s scripts/tests -v` — **113 тестов**, exit 0;
- `python scripts/model_parity_surfaces.py --check` — **green**, exit 0: матрица и реестр
  исключений не менялись (3403/3403);
- `prettier --check --end-of-line auto README.md README.ru.md CHANGELOG.md docs/*.md
tools/soundcore-device-faker/README.md desktop/ui/*.md .agents/skills/*/SKILL.md` — OK.

Неизменность доказана поимённо: 327 удалённых из `lib.rs` строк блока побайтово равны телу нового
модуля, кроме 5 строк из списка выше (4 `pub(crate)` и путь doc-ссылки); `lib.rs` точно
восстанавливается из базовой версии удалением блока с разделителем и добавлением 5 строк
(`mod value_types;` и `pub use` на 4 строки), других удалений и добавлений в `lib.rs` нет (3 хунка,
−328/+5). `git diff --color-moved=dimmed-zebra` распознаёт 322 из 327 строк блока с обеих сторон;
нераспознанные 5 удалений — те же 4 `pub(crate)` и doc-ссылка, нераспознанное удаление — пустой
разделитель; нераспознанные добавления — 5 изменённых строк нового модуля, 4 строки шапки модуля и
5 строк `mod`/`pub use` в корне. Публичная поверхность сверена по rustdoc, собранному на базе и на
ветке: полный индекс элементов crate `all.html` совпадает побайтово, все 933 общих файла rustdoc
крейта совпадают после нормализации только `Source`-ссылок (файл и диапазон строк), удалённых
страниц нет, новых страниц — 11 redirect-страниц `value_types/<вид>.<Имя>.html` на
`../../openscl4_models/<вид>.<Имя>.html` (по одной на каждый реэкспортированный тип). Новых публичных
имён нет, публичные пути прежние; rustdoc на ветке выдаёт то же единственное предупреждение
`private_intra_doc_links` о `dual_with_peers` (строка 977), что и база (строка 972).

Следующий split по §Ф1 — второй срез типов значений, строки 2385–2776 (392 строки): `BUTTON_GESTURES`,
`button_index`, парные кнопочные типы (`PairedButtonStatus`, `PairedButtonConfiguration`,
`PairedButtonWrite`, `PairedButtonTable`, `PairedButtonExpectation`), `ColorfulLightsSetting` и
`ColorfulLightsWrite`, `VolumeBalanceWrite`, `PairedState`, `ManagedSoundModeField` и
`ManagedSoundModeWrite`, `SoundModeControls`, `EqualizerWrite`, `IdentityFirmware` и
`A3954SoundModeControls`. Затем `DeviceState` с impl и `impl ModelDriver` переносятся последними.

## 11. Ф1: шестой структурный split `models/src/lib.rs` → `value_types.rs`

Шестой PR фазы Ф1 плана дедупликации («разрезать god-файлы», `Refs #312`), продолжение §6–§10:
чистый структурный раскол `core/crates/models/src/lib.rs` без изменения поведения, публичного API
и данных. Ветка `codex/phase2-values2-split`, worktree `D:\OpenSCL4-wt\phase2-values2-split`, база
`13021026a` (`origin/master` после пятого split, §10),
`CARGO_TARGET_DIR=D:\OpenSCL4-target\phase2-values2-split`.

Выбран следующий блок из §Ф1 плана — второй срез типов значений, который §10 называл следующим
кандидатом («строки 2385–2776, 392 строки»). На этой базе блок занимает строки 2385–2776 (392
строки): `BUTTON_GESTURES`, `button_index`, парные кнопочные типы (`PairedButtonStatus`,
`PairedButtonConfiguration`, `PairedButtonWrite`, `PairedButtonTable`, `PairedButtonExpectation`),
`ColorfulLightsSetting` и `ColorfulLightsWrite`, `VolumeBalanceWrite`, `PairedState`,
`ManagedSoundModeField` и `ManagedSoundModeWrite`, `SoundModeControls`, `EqualizerWrite`,
`IdentityFirmware` и `A3954SoundModeControls` с их `impl`-блоками. `DeviceState` с impl,
`impl ModelDriver` и типы значений после `impl DeviceState` в этот PR не входят.

Блок дословно перенесён в существующий приватный модуль
[`core/crates/models/src/value_types.rs`](../core/crates/models/src/value_types.rs) — модуль
дополнен, первый срез §10 остаётся в нём же. Корень crate расширяет `pub use value_types::{…}` с 11
до 24 публичных имён и импортирует 4 внутренних имени обычным `use`. Публичные пути
`openscl4_models::<Тип>` не изменились; поля, варианты, атрибуты и doc-комментарии перенесённых
строк не менялись, кроме 17 строк, где переезд потребовал видимости:

- 5 внутренних объявлений получили видимость в приватном модуле, иначе корень и соседние
  `a3004.rs`/`a3027.rs`/`a3035.rs`/… их не увидят: `button_index`, `PairedButtonTable`,
  `SoundModeControls` и `A3954SoundModeControls` стали `pub`, а метод
  `PairedButtonTable::configuration` — `pub(crate)`. Модуль приватный, поэтому `pub` даёт ту же
  crate-видимость; для элементов модуля clippy требует `pub` вместо `pub(crate)`
  (`redundant_pub_crate`, так же в §6–§7), а к методам этот lint не применяется — четыре хелпера
  §10 остались `pub(crate)`;
- 12 полей четырёх структур, которые корень собирает литералами (`PairedButtonWrite`,
  `PairedButtonExpectation`, `VolumeBalanceWrite`, `A3954SoundModeControls`), получили `pub(crate)`.
  Публичных имён это не добавляет: модуль приватный, поэтому ни `pub`, ни `pub(crate)` в rustdoc не
  попадают.

`SettingId`, его хеши и сериализация не затронуты.

| Метрика                                                 |                        До |                     После |
| ------------------------------------------------------- | ------------------------: | ------------------------: |
| `core/crates/models/src/lib.rs`, product-строки         |                     7 528 |                     7 139 |
| `core/crates/models/src/lib.rs`, физические строки      |                     8 819 |                     8 430 |
| `core/crates/models/src/value_types.rs`, product-строки |                       331 |                       729 |
| `core/crates`, product-строки                           |                    31 502 |                    31 511 |
| `core/crates`, product-файлов / исходных файлов         |                  55 / 121 |                  55 / 121 |
| Максимальный product-файл                               | `models/src/lib.rs` 7 528 | `models/src/lib.rs` 7 139 |

Числа — `python scripts/dedup_metrics.py`. `lib.rs` уменьшился на 389 строк (392 перенесённые + 1
разделитель − 4 строки чистого роста корня: 4-строчный `pub use` стал 8-строчным). Product-строки
`core/crates` выросли на 9 = 398 строк нового фрагмента `value_types.rs` (392 строки блока + пустая
строка-разделитель + 5 строк импортов в шапке) − 389 удалённых из `lib.rs`, а не новый код. Порог
1 500 product-строк `lib.rs` пока превышает (7 139): сплит рассчитан на несколько PR.

Гейт на ветке (все шаги зелёные, логи в `D:\OpenSCL4-target\phase2-values2-split\gate`):

- `cargo fmt --all --check` — exit 0;
- `cargo test --locked -p openscl4-models -p openscl4-session` — **1 391 passed, 0 failed**, ровно
  столько же тестов, сколько на базе до изменения (1 391);
- `cargo test --locked -p openscq30-lib -p openscq30-desktop` — **891 passed, 0 failed, 2 ignored**
  (doctests), столько же, сколько на базе (891 + 2);
- `cargo clippy --locked -p openscl4-models --all-targets -- -D warnings` — 0 предупреждений;
  `cargo clippy --locked -p openscq30-lib -p openscq30-desktop -p openscq30-android --all-targets
-- -D warnings` — 0 предупреждений;
- `cargo build --locked -p openscq30-desktop --bin openscl4` — exit 0;
- `python -m unittest discover -s scripts/tests -v` — **113 тестов**, exit 0;
- `python scripts/model_parity_surfaces.py --check` — **green**, exit 0: матрица и реестр исключений
  не менялись (3403/3403);
- `prettier --check --end-of-line auto README.md README.ru.md CHANGELOG.md docs/*.md
tools/soundcore-device-faker/README.md desktop/ui/*.md .agents/skills/*/SKILL.md` — OK.

Неизменность доказана поимённо: 392 удалённые из `lib.rs` строки блока побайтово равны телу нового
фрагмента `value_types.rs`, кроме 17 строк видимости (4 `pub`-объявления, `pub(crate)`-метод и 12
полей); `lib.rs` точно восстанавливается из базовой версии удалением блока с разделителем и заменой
4-строчного `pub use value_types::{…}` на 8 строк (`use value_types::{…}` и расширенный `pub use`),
других удалений и добавлений в `lib.rs` нет (3 хунка, −395/+6). `git diff --color-moved=dimmed-zebra`
распознаёт 374 побайтово совпадающих строки с каждой стороны; непарные удаления — 17 строк
видимости, закрывающая `}` блока, пустой разделитель, 2 строки старого `pub use` и строка шапки
модуля; непарные добавления — те же 17 строк видимости, закрывающая `}`, разделитель, 6 строк
шапки модуля и 6 строк корня. Публичная поверхность сверена по rustdoc, собранному на базе и на
ветке: полный индекс элементов crate `all.html` совпадает побайтово, все **944** общих файла
`openscl4_models/` совпадают после нормализации только `Source`-ссылок (файл и диапазон строк),
удалённых страниц нет, новых страниц — **13** redirect-страниц `value_types/<вид>.<Имя>.html` на
`../../openscl4_models/<вид>.<Имя>.html` (по одной на каждый реэкспортированный публичный элемент,
включая `constant.BUTTON_GESTURES`). Новых публичных имён нет, публичные пути прежние. Служебные
файлы impl-индекса `trait.impl/**/*.js` выросли вдвое по числу записей: rustdoc регистрирует impl
реэкспортированного типа и по пути `value_types`; после нормализации этого пути набор записей тот
же (99 = 99), отрендеренные страницы типов совпадают. Rustdoc на ветке выдаёт то же единственное
предупреждение `private_intra_doc_links` о `dual_with_peers` (строка 981), что и база (строка 977;
разница в 4 строки — чистый рост корня).

Следующий split по §Ф1 — оставшиеся типы значений после `impl DeviceState`, строки 4325–5060
(736 строк): `BatteryLevels`, `SoundMode` с impl, `ImmersiveExperience`, `TransparencyMode`,
`NoiseCancelingMode`, `TransportationMode`, `MultiSceneNoiseCanceling`, `AmbientNoiseCancelingMode`,
`ExtendedSoundModeSetting`/`ExtendedSubmodeControls`/`ExtendedSoundModes`, `SoundModeSetting`,
`SpatialAudio*` и `SoundModeWrite` — в новый модуль тем же паттерном. Затем `EQUALIZER_*` и
`EqualizerSetting` с оставшимися типами кнопок; `DeviceState` с impl и `impl ModelDriver`
переносятся последними.

## 12. Ф1: седьмой структурный split `models/src/lib.rs` → `sound_values.rs`

Седьмой PR фазы Ф1 плана дедупликации («разрезать god-файлы», `Refs #312`), продолжение §6–§11:
чистый структурный раскол `core/crates/models/src/lib.rs` без изменения поведения, публичного
API и данных. Ветка `codex/phase2-sound-values-split`, worktree
`D:\OpenSCL4-wt\phase2-sound-values-split`, база `bb97fc514` (`origin/master` после шестого split,
§11), `CARGO_TARGET_DIR=D:\OpenSCL4-target\phase2-sound-values-split`.

Выбран следующий блок из §Ф1 плана — оставшиеся типы значений после `impl DeviceState`, которые
§11 называл следующим кандидатом («строки 4325–5060, 736 строк»). На этой базе блок занимает
строки 4325–5060 (736 строк): `BatteryLevels`, `SoundMode`, `ImmersiveExperience`,
`TransparencyMode`, `NoiseCancelingMode`, `TransportationMode`, `MultiSceneNoiseCanceling`,
`AmbientNoiseCancelingMode`, `ExtendedSoundModeSetting`, `ExtendedSubmodeControls`,
`ExtendedSoundModes`, `SoundModeSetting`, `SpatialAudioMode`, `SpatialAudioMusicMode`,
`SpatialAudioState`, `SpatialAudioWrite`, `SpatialAudioCommand` и `SoundModeWrite` с их
`impl`-блоками. `DeviceState` с impl, `impl ModelDriver` и типы значений после блока (кнопки,
`SettingsSnapshot`, `AutoPowerOff*`, `FirmwareVersion`, `ModelError`) в этот PR не входят.

Блок дословно перенесён в приватный модуль
[`core/crates/models/src/sound_values.rs`](../core/crates/models/src/sound_values.rs); корень crate
объявляет `mod sound_values;` и реэкспортирует 18 публичных типов через
`pub use sound_values::{…}`. Публичные пути `openscl4_models::<Тип>` не изменились; поля,
варианты, атрибуты и doc-комментарии перенесённых строк не менялись, кроме 12 строк, где переезд
потребовал видимости:

- шесть приватных методов `decode` получили `pub(crate)` — `SoundMode`, `TransparencyMode`,
  `NoiseCancelingMode`, `TransportationMode`, `MultiSceneNoiseCanceling` и
  `AmbientNoiseCancelingMode` декодируются корнем и соседними модулями драйверов (`a3004`,
  `a3027`, …, `d1202`);
- `ExtendedSoundModes::with_change` и `SoundModeWrite::new` стали `pub(crate)` — их вызывает
  корневой `DeviceState`;
- поле `ExtendedSoundModes::block` и три поля `SpatialAudioCommand` стали `pub(crate)` — корневой
  декодер собирает и читает блок, а тест корня сравнивает `SpatialAudioCommand` литералом.

Публичных имён это не добавляет: модуль приватный, а `pub(crate)` в rustdoc не попадает.
`SettingId`, его хеши и сериализация не затронуты.

| Метрика                                                  |                        До |                     После |
| -------------------------------------------------------- | ------------------------: | ------------------------: |
| `core/crates/models/src/lib.rs`, product-строки          |                     7 139 |                     6 410 |
| `core/crates/models/src/lib.rs`, физические строки       |                     8 430 |                     7 701 |
| `core/crates/models/src/sound_values.rs`, product-строки |                         — |                       740 |
| `core/crates`, product-строки                            |                    31 511 |                    31 522 |
| `core/crates`, product-файлов / исходных файлов          |                  55 / 121 |                  56 / 122 |
| Максимальный product-файл                                | `models/src/lib.rs` 7 139 | `models/src/lib.rs` 6 410 |

Числа — `python scripts/dedup_metrics.py`. `lib.rs` уменьшился на 729 строк (736 перенесённых + 1
разделитель − 8 строк чистого роста корня: строка `mod sound_values;` и 7-строчный
`pub use sound_values::{…}`); product-строки `core/crates` выросли на 11 = 740 строк нового модуля
(736 перенесённых + 4 строки шапки) + 8 строк корня − 737 удалённых, а не новый код. Порог 1 500
product-строк `lib.rs` пока превышает (6 410): сплит рассчитан на несколько PR.

Гейт на ветке (все шаги зелёные, логи в `D:\OpenSCL4-target\phase2-sound-values-split\gate`):

- `cargo fmt --all --check` — exit 0;
- `cargo test --locked -p openscl4-models -p openscl4-session` — **1 391 passed, 0 failed**, ровно
  столько же, сколько на базе до изменения (тем же прогоном измерено 1 391);
- `cargo test --locked -p openscq30-lib -p openscq30-desktop` — **891 passed, 0 failed, 2 ignored**
  (doctests), столько же, сколько на базе (891 + 2);
- `cargo clippy --locked -p openscl4-models --all-targets -- -D warnings` — 0 предупреждений;
  `cargo clippy --locked -p openscq30-lib -p openscq30-desktop -p openscq30-android --all-targets
-- -D warnings` — 0 предупреждений;
- `cargo build --locked -p openscq30-desktop --bin openscl4` — exit 0;
- `cargo test --locked -p openscl4-transport-mock` — exit 0, 8 тестов: пути
  `openscl4_models::SoundModeWrite` и соседние резолвятся из другого crate;
- `python -m unittest discover -s scripts/tests -v` — **113 тестов**, exit 0;
- `python scripts/model_parity_surfaces.py --check` — **green**, exit 0: матрица и реестр
  исключений не менялись (3403/3403);
- `prettier --check --end-of-line auto README.md README.ru.md CHANGELOG.md docs/*.md
tools/soundcore-device-faker/README.md desktop/ui/*.md .agents/skills/*/SKILL.md` — OK.

Неизменность доказана поимённо: 736 удалённых из `lib.rs` строк блока побайтово равны телу нового
модуля, кроме 12 строк видимости (6 `decode`, `with_change`, `new`, поле `block` и три поля
`SpatialAudioCommand`); `lib.rs` точно восстанавливается из базовой версии удалением блока с
разделителем и добавлением 8 строк (`mod sound_values;` и 7-строчный `pub use sound_values::{…}`),
других удалений и добавлений в `lib.rs` нет (3 хунка, −737/+8). `git diff --color-moved=zebra`
распознаёт 724 из 736 строк блока с обеих сторон; непарные 12 удалений и 12 добавлений — строки
видимости, ещё 4 добавления — шапка модуля, 8 добавлений — строка `mod` и `pub use` корня, одно
непарное удаление — пустой разделитель. Публичная поверхность сверена по rustdoc, собранному на
базе и на ветке: полный индекс элементов crate `all.html` совпадает побайтово, все **957** общих
файлов `openscl4_models/` совпадают после нормализации только `Source`-ссылок (файл и диапазон
строк), удалённых страниц нет, новых страниц — **18** redirect-страниц
`sound_values/<вид>.<Имя>.html` на `../../openscl4_models/<вид>.<Имя>.html` (по одной на каждый
реэкспортированный публичный элемент). Новых публичных имён нет, публичные пути прежние. Rustdoc
на ветке выдаёт то же единственное предупреждение `private_intra_doc_links` о `dual_with_peers`
(строка 989), что и база (строка 981; разница в 8 строк — чистый рост корня).

Следующий split по §Ф1 — `EQUALIZER_BANDS`/`EQUALIZER_MIN_GAIN`/`EQUALIZER_MAX_GAIN` и
`EqualizerSetting` с impl (на этой ветке строки 4333–4368, 36 строк) в отдельный модуль тем же
паттерном; затем оставшиеся типы кнопок (`Button` … `DualButtonWrite`), `SettingsSnapshot`,
`AutoPowerOff*`, `FirmwareVersion` и `ModelError`. `DeviceState` с impl и `impl ModelDriver`
переносятся последними.

## 13. Ф1: восьмой структурный split `models/src/lib.rs` → `equalizer_button_values.rs`

Восьмой PR фазы Ф1 плана дедупликации («разрезать god-файлы», `Refs #312`), продолжение §6–§12:
чистый структурный раскол `core/crates/models/src/lib.rs` без изменения поведения, публичного
API и данных. Ветка `codex/phase2-eq-values-split`, worktree
`D:\OpenSCL4-wt\phase2-eq-values-split`, база `8506fc95e` (`origin/master` после седьмого split,
§12), `CARGO_TARGET_DIR=D:\OpenSCL4-target\phase2-eq-values-split`.

Выбран следующий блок из §Ф1 плана — тот, который §12 называл следующим кандидатом
(«`EQUALIZER_BANDS`/`EQUALIZER_MIN_GAIN`/`EQUALIZER_MAX_GAIN` и `EqualizerSetting` с impl»), вместе
с прилегающим срезом классических кнопочных value-типов. На этой базе блок занимает строки
4333–4662 (330 строк): три константы `EQUALIZER_*` и `EqualizerSetting` с impl, `Button` и
`Gesture` с impl, `ButtonStatus`, `ButtonConfiguration`, `ButtonWrite`, `ButtonExpectation` и
`StereoEqualizer`. `DeviceState` с impl и `impl ModelDriver` не входят; семейные и парные кнопочные
типы (`FamilyButton` … `DualButtonWrite`, `ButtonWriteFrame`), `ButtonAction` и
`DoublePressConfiguration`, `SettingsSnapshot`, `AutoPowerOff*`, `FirmwareVersion` и `ModelError`
остаются на следующие PR.

Блок дословно перенесён в приватный модуль
[`core/crates/models/src/equalizer_button_values.rs`](../core/crates/models/src/equalizer_button_values.rs);
корень crate объявляет `mod equalizer_button_values;` и реэкспортирует 11 публичных имён через
`pub use equalizer_button_values::{…}`. Публичные пути `openscl4_models::<Имя>` не изменились;
поля, варианты, атрибуты и doc-комментарии перенесённых строк не менялись, кроме 9 строк, где
переезд потребовал видимости: три поля `ButtonWrite` (`body`, `enabled`, `expected`) и шесть полей
`ButtonExpectation` (`button`, `gesture`, `tws_connected`, `action`, `enabled`, `host_device`)
получили `pub(crate)`, потому что корневой `DeviceState` собирает обе структуры литералами в
`button_write` и читает их поля в `button_write_matches`. Публичных имён это не добавляет: модуль
приватный, поэтому `pub(crate)` в rustdoc не попадает. `SettingId`, его хеши и сериализация не
затронуты.

| Метрика                                                             |                        До |                     После |
| ------------------------------------------------------------------- | ------------------------: | ------------------------: |
| `core/crates/models/src/lib.rs`, product-строки                     |                     6 410 |                     6 084 |
| `core/crates/models/src/lib.rs`, физические строки                  |                     7 701 |                     7 375 |
| `core/crates/models/src/equalizer_button_values.rs`, product-строки |                         — |                       334 |
| `core/crates`, product-строки                                       |                    31 522 |                    31 530 |
| `core/crates`, product-файлов / исходных файлов                     |                  56 / 122 |                  57 / 123 |
| Максимальный product-файл                                           | `models/src/lib.rs` 6 410 | `models/src/lib.rs` 6 084 |

Числа — `python scripts/dedup_metrics.py`. `lib.rs` уменьшился на 326 строк (330 перенесённых + 1
разделитель − 5 строк чистого роста корня: строка `mod equalizer_button_values;` и 4-строчный
`pub use equalizer_button_values::{…}`); product-строки `core/crates` выросли на 8 = 334 строки
нового модуля (330 перенесённых + 4 строки шапки) + 5 строк корня − 331 удалённая, а не новый код.
Порог 1 500 product-строк `lib.rs` пока превышает (6 084): сплит рассчитан на несколько PR.

Гейт на ветке (все шаги зелёные, логи в `D:\OpenSCL4-target\phase2-eq-values-split\gate`):

- `cargo fmt --all --check` — exit 0;
- `cargo test --locked -p openscl4-models -p openscl4-session` — **1 391 passed, 0 failed**, ровно
  столько же, сколько на базе до изменения (тем же прогоном измерено 1 391);
- `cargo test --locked -p openscq30-lib -p openscq30-desktop` — **891 passed, 0 failed, 2 ignored**
  (doctests), столько же, сколько на базе (891 + 2);
- `cargo clippy --locked -p openscl4-models --all-targets -- -D warnings` — 0 предупреждений;
  `cargo clippy --locked -p openscq30-lib -p openscq30-desktop -p openscq30-android --all-targets
-- -D warnings` — 0 предупреждений;
- `cargo build --locked -p openscq30-desktop --bin openscl4` — exit 0;
- `cargo test --locked -p openscl4-transport-mock` — exit 0, 8 тестов: пути
  `openscl4_models::Button` и соседние резолвятся из другого crate;
- `python -m unittest discover -s scripts/tests -v` — **113 тестов**, exit 0;
- `python scripts/model_parity_surfaces.py --check` — **green**, exit 0: матрица и реестр
  исключений не менялись (3403/3403);
- `prettier --check --end-of-line auto README.md README.ru.md CHANGELOG.md docs/*.md
tools/soundcore-device-faker/README.md desktop/ui/*.md .agents/skills/*/SKILL.md` — OK.

Неизменность доказана поимённо: 330 удалённых из `lib.rs` строк блока побайтово равны телу нового
модуля, кроме 9 строк видимости; `lib.rs` точно восстанавливается из базовой версии удалением блока
с разделителем и добавлением 5 строк (`mod equalizer_button_values;` и 4-строчный `pub use`),
других удалений и добавлений в `lib.rs` нет (3 хунка, −331/+5). `git diff --color-moved=zebra`
распознаёт 321 из 330 строк блока с обеих сторон; непарные 9 удалений и 9 добавлений — строки
видимости, ещё 4 добавления — шапка модуля, 5 добавлений — строка `mod` и `pub use` корня, одно
непарное удаление — пустой разделитель. Публичная поверхность сверена по rustdoc, собранному на
базе и на ветке: полный индекс элементов crate `all.html` совпадает побайтово, все **975** общих
файлов `openscl4_models/` совпадают после нормализации только `Source`-ссылок (файл и диапазон
строк; 41 страница отличается только ими), удалённых страниц нет, новых страниц — **11**
redirect-страниц `equalizer_button_values/<вид>.<Имя>.html` на
`../../openscl4_models/<вид>.<Имя>.html` (по одной на каждый реэкспортированный публичный элемент).
Новых публичных имён нет, публичные пути прежние. Rustdoc на ветке выдаёт то же единственное
предупреждение `private_intra_doc_links` о `dual_with_peers` (строка 994), что и база (строка 989;
разница в 5 строк — чистый рост корня).

Следующий split по §Ф1 — семейные и парные кнопочные типы (`FamilyButton` … `DualButtonWrite`,
`ButtonWriteFrame`), затем `ButtonAction`/`DoublePressConfiguration`, `SettingsSnapshot`,
`AutoPowerOff*`, `FirmwareVersion` и `ModelError`; `DeviceState` с impl и `impl ModelDriver`
переносятся последними.

## 14. Ф1: девятый структурный split `models/src/lib.rs` → `settings_values.rs`

Девятый PR фазы Ф1 плана дедупликации («разрезать god-файлы», `Refs #312`), продолжение §6–§13:
чистый структурный раскол `core/crates/models/src/lib.rs` без изменения поведения, публичного
API и данных. Ветка `codex/phase2-button-values-split`, worktree
`D:\OpenSCL4-wt\phase2-button-values-split`, база `33a194a20` (`origin/master` после восьмого split,
§13), `CARGO_TARGET_DIR=D:\OpenSCL4-target\phase2-button-values-split`.

Выбран следующий связный блок из §Ф1 плана — срез кнопочно-настроечных value-типов после
`impl DeviceState`, который §13 называл в числе следующих кандидатов. На этой базе блок занимает
строки 4914–5411 (498 строк): `ButtonAction`, `DoublePressConfiguration`, `AmbientSoundModeCycle`,
`VolumeLimitRefreshRate`, `LimitHighVolume`, `SettingsSnapshot`, `AutoPowerOff`,
`AutoPowerOffSetting`, `AutoPowerOffWrite` и `FirmwareVersion` с их `impl`-блоками, а также семь
crate-приватных helper-функций, лежащих в том же срезе: `canonical_band_bytes`, `drc_band_bytes`,
`decode_flag`, `auto_power_off_fields`, `ambient_sound_mode_controls`,
`clamp_custom_noise_canceling`, `ambient_sound_mode_write_body`. Семейные и парные кнопочные типы
(`FamilyButton` … `DualButtonWrite`, `ButtonWriteFrame`), `AmbientSoundModeCycleWrite`/
`AmbientSoundModeCycleState` и `ModelError` в этот PR не входят; `DeviceState` с impl и
`impl ModelDriver` не трогаются.

Блок дословно перенесён в приватный модуль
[`core/crates/models/src/settings_values.rs`](../core/crates/models/src/settings_values.rs); корень
crate объявляет `mod settings_values;`, реэкспортирует 10 публичных типов через
`pub use settings_values::{…}` и импортирует семь crate-приватных функций через
`use settings_values::{…}`. Публичные пути `openscl4_models::<Имя>` не изменились; поля, варианты,
атрибуты и doc-комментарии перенесённых строк не менялись, кроме восьми строк. Семь
crate-приватных helper-функций объявлены `pub` вместо `pub(crate)`: clippy `redundant_pub_crate`
требует `pub` для элемента приватного модуля, чья видимость и так ограничена crate (§6 применял
тот же приём к внутренним константам); эффективная видимость не изменилась, публичных имён это не
добавляет — модуль приватный, в rustdoc его `pub`-элементы не попадают. Восьмая строка — doc-ссылка:
комментарий `DoublePressConfiguration` ссылался на `[`ButtonConfiguration`]`, а в новом модуле это
имя не в области видимости, поэтому ссылка записана как
`[`ButtonConfiguration`](crate::ButtonConfiguration)` с прежним текстом — отрисованная страница не
изменилась. Строк видимости на публичных полях и методах не потребовалось: корень собирает
`SettingsSnapshot`, `AutoPowerOff` и `LimitHighVolume` только из публичных полей, а
`AutoPowerOffWrite` и `FirmwareVersion` — через публичные конструкторы (`AutoPowerOffWrite::new`,
`FirmwareVersion::new`) и `pub(crate)`-методы, переехавшие вместе с их impl. `SettingId`, его хеши и
сериализация не затронуты.

| Метрика                                                     |                        До |                     После |
| ----------------------------------------------------------- | ------------------------: | ------------------------: |
| `core/crates/models/src/lib.rs`, product-строки             |                     6 084 |                     5 595 |
| `core/crates/models/src/lib.rs`, физические строки          |                     7 375 |                     6 886 |
| `core/crates/models/src/settings_values.rs`, product-строки |                         — |                       507 |
| `core/crates`, product-строки                               |                    31 530 |                    31 548 |
| `core/crates`, product-файлов / исходных файлов             |                  57 / 123 |                  58 / 124 |
| Максимальный product-файл                                   | `models/src/lib.rs` 6 084 | `models/src/lib.rs` 5 595 |

Числа — `python scripts/dedup_metrics.py`. `lib.rs` уменьшился на 489 строк (498 перенесённых + 1
разделитель − 10 строк чистого роста корня: строка `mod settings_values;`, 5-строчный
`pub use settings_values::{…}` и 4-строчный `use settings_values::{…}`); product-строки
`core/crates` выросли на 18 = 507 строк нового модуля (498 перенесённых + 9 строк шапки) + 10 строк
корня − 499 удалённых, а не новый код. Порог 1 500 product-строк `lib.rs` пока превышает (5 595):
сплит рассчитан на несколько PR.

Гейт на ветке (все шаги зелёные, логи в `D:\OpenSCL4-target\phase2-button-values-split\gate`):

- `cargo fmt --all --check` — exit 0;
- `cargo test --locked -p openscl4-models -p openscl4-session` — **1 391 passed, 0 failed**, ровно
  столько же, сколько на базе до изменения (тем же прогоном измерено 1 391);
- `cargo test --locked -p openscq30-lib -p openscq30-desktop` — **891 passed, 0 failed, 2 ignored**
  (doctests), столько же, сколько на базе (891 + 2);
- `cargo clippy --locked -p openscl4-models --all-targets -- -D warnings` — 0 предупреждений;
  `cargo clippy --locked -p openscq30-lib -p openscq30-desktop -p openscq30-android --all-targets
-- -D warnings` — 0 предупреждений;
- `cargo build --locked -p openscq30-desktop --bin openscl4` — exit 0;
- `cargo test --locked -p openscl4-transport-mock` — exit 0, 8 тестов: пути
  `openscl4_models::ButtonAction`, `openscl4_models::SettingsSnapshot` и соседние резолвятся из
  другого crate;
- `python -m unittest discover -s scripts/tests -v` — **113 тестов**, exit 0;
- `python scripts/model_parity_surfaces.py --check` — **green**, exit 0: матрица и реестр
  исключений не менялись (3403/3403);
- `prettier --check --end-of-line auto README.md README.ru.md CHANGELOG.md docs/*.md
tools/soundcore-device-faker/README.md desktop/ui/*.md .agents/skills/*/SKILL.md` — OK.

Неизменность доказана поимённо: 490 из 498 удалённых из `lib.rs` строк блока побайтово равны телу
нового модуля; остальные 8 — семь строк видимости (`pub(crate)` → `pub`) и строка doc-ссылки выше,
у которой меняется только цель ссылки при прежнем тексте. `lib.rs` точно восстанавливается из
базовой версии удалением блока с разделителем и добавлением 10 строк (`mod settings_values;`,
`pub use settings_values::{…}` и `use settings_values::{…}`), других удалений и добавлений в
`lib.rs` нет (3 хунка, −499/+10). `git diff --color-moved=zebra` распознаёт 490 из 498 строк блока
с обеих сторон; непарные 8 удалений и 8 добавлений — семь строк видимости и строка doc-ссылки, одно
непарное удаление — пустой разделитель, 10 добавлений — строка `mod` и `pub use`/`use` корня, 9
добавлений — шапка модуля. Публичная поверхность сверена по rustdoc, собранному на базе и
на ветке: полный индекс элементов crate
`all.html` совпадает побайтово, все **986** общих файлов `openscl4_models/` совпадают после
нормализации только `Source`-ссылок (файл и диапазон строк; 30 страниц отличаются только ими),
удалённых страниц нет, новых страниц — **11**: 10 redirect-страниц
`openscl4_models/settings_values/<вид>.<Имя>.html` на `../<вид>.<Имя>.html` (по одной на каждый
реэкспортированный публичный элемент) и новая страница исходника `settings_values.rs.html`. Новых
публичных имён нет, публичные пути прежние. Rustdoc на ветке выдаёт то же единственное
предупреждение `private_intra_doc_links` о `dual_with_peers` (строка 1 004), что и база (строка
994; разница в 10 строк — чистый рост корня).

Следующий split по §Ф1 — семейные и парные кнопочные типы (`FamilyButton` … `DualButtonWrite`,
`ButtonWriteFrame`), на этой ветке строки 4348–4765 (418 строк); затем
`AmbientSoundModeCycleWrite`/`AmbientSoundModeCycleState` (4767–4788) и `ModelError` (4924–5141);
`DeviceState` с impl и `impl ModelDriver` переносятся последними.

## 15. Ф1: десятый структурный split `models/src/lib.rs` → `family_button_values.rs`

Десятый PR фазы Ф1 плана дедупликации («разрезать god-файлы», `Refs #312`), продолжение §6–§14:
чистый структурный раскол `core/crates/models/src/lib.rs` без изменения поведения, публичного
API и данных. Ветка `codex/phase2-family-buttons-split`, worktree
`D:\OpenSCL4-wt\phase2-family-buttons-split`, база `db2baedb6` (`origin/master` после девятого
split, §14), `CARGO_TARGET_DIR=D:\OpenSCL4-target\phase2-family-buttons-split`.

Выбран следующий связный блок из §Ф1 плана — семейные и парные кнопочные типы после
`impl DeviceState`, который §14 называл следующим кандидатом. На этой базе блок занимает строки
4348–4788 (441 строка): типы семейной раскладки `FamilyButton`, `FamilyButtonStatus`,
`FAMILY_BUTTON_COUNT`, `FamilyButtonConfiguration`, `FamilyButtonExpectation` и
`FamilyButtonWrite`, парные типы `DualButton`, `DualButtonStatus`, `DualButtonConfiguration`,
`ButtonWriteFrame` и `DualButtonWrite`, а также `AmbientSoundModeCycleWrite` и
`AmbientSoundModeCycleState` с их `impl`-блоками. `ModelError` (4488–4705) и идущая за ним зона
приватных функций декодирования, `DeviceState` с impl и `impl ModelDriver` в этот PR не входят.

Блок дословно перенесён в приватный модуль
[`core/crates/models/src/family_button_values.rs`](../core/crates/models/src/family_button_values.rs);
корень crate объявляет `mod family_button_values;` и реэкспортирует 12 публичных типов и
`FAMILY_BUTTON_COUNT` через `pub use family_button_values::{…}`. Публичные пути
`openscl4_models::<Имя>` не изменились; поля, варианты, атрибуты и doc-комментарии перенесённых
строк не менялись, кроме трёх строк: поля `FamilyButtonWrite` (`body`, `enabled`, `expected`)
получили видимость `pub(crate)`. Приватное поле в корне crate видно всему crate (корень — предок
всех модулей), а в приватном дочернем модуле — только его поддереву; корень собирает
`FamilyButtonWrite` структурным литералом в `DeviceState::family_button_write`, поэтому
`pub(crate)` возвращает прежнюю эффективную видимость. Публичных имён это не добавляет: поле
недоступно вне crate, как и раньше, и в rustdoc не попадает. Crate-приватных свободных функций в
блоке нет, поэтому `use`-импорта корня не понадобилось; crate-приватные методы (`new`, `set`,
`decode`, `tws_low_bits`, `tws_low_bits_with_flags`, `action_byte`, `with_current_action`,
`with_current_enabled`, `enabled_byte`) переехали вместе с impl и остались `pub(crate)`, как и
приватный `half`.

| Метрика                                                          |                        До |                     После |
| ---------------------------------------------------------------- | ------------------------: | ------------------------: |
| `core/crates/models/src/lib.rs`, product-строки                  |                     5 595 |                     5 159 |
| `core/crates/models/src/lib.rs`, физические строки               |                     6 886 |                     6 450 |
| `core/crates/models/src/family_button_values.rs`, product-строки |                         — |                       445 |
| `core/crates`, product-строки                                    |                    31 548 |                    31 557 |
| `core/crates`, product-файлов / исходных файлов                  |                  58 / 124 |                  59 / 125 |
| Максимальный product-файл                                        | `models/src/lib.rs` 5 595 | `models/src/lib.rs` 5 159 |

Числа — `python scripts/dedup_metrics.py`. `lib.rs` уменьшился на 436 product-строк: 442 удалённые
физические строки (441 строка блока + 1 пустой разделитель) минус 6 строк чистого роста корня
(строка `mod family_button_values;` и 5-строчный `pub use family_button_values::{…}`);
product-строки `core/crates` выросли на 9 = 445 строк нового модуля (441 перенесённая + 4 строки
шапки: doc-комментарий модуля, `use` и два разделителя) + 6 строк корня − 442 удалённых, а не
новый код. Порог 1 500 product-строк `lib.rs` пока превышает (5 159): сплит рассчитан на
несколько PR.

Гейт на ветке (все шаги зелёные, логи в `D:\OpenSCL4-target\phase2-family-buttons-split\gate`):

- `cargo fmt --all --check` — exit 0;
- `cargo test --locked -p openscl4-models -p openscl4-session` — **1 391 passed, 0 failed**, ровно
  столько же, сколько на базе до изменения (тем же прогоном измерено 1 391);
- `cargo test --locked -p openscq30-lib -p openscq30-desktop` — **891 passed, 0 failed, 2 ignored**
  (doctests), столько же, сколько на базе (891 + 2);
- `cargo clippy --locked -p openscl4-models --all-targets -- -D warnings` — 0 предупреждений;
  `cargo clippy --locked -p openscq30-lib -p openscq30-desktop -p openscq30-android --all-targets
-- -D warnings` — 0 предупреждений;
- `cargo build --locked -p openscq30-desktop --bin openscl4` — exit 0;
- `cargo test --locked -p openscl4-transport-mock` — exit 0, 8 тестов: пути
  `openscl4_models::FamilyButton`, `openscl4_models::DualButton` и соседние резолвятся из
  другого crate;
- `python -m unittest discover -s scripts/tests -v` — **113 тестов**, exit 0;
- `python scripts/model_parity_surfaces.py --check` — **green**, exit 0: матрица и реестр
  исключений не менялись (3403/3403);
- `prettier --check --end-of-line auto README.md README.ru.md CHANGELOG.md docs/*.md
tools/soundcore-device-faker/README.md desktop/ui/*.md .agents/skills/*/SKILL.md` — OK.

Неизменность доказана поимённо: 438 из 441 удалённой из `lib.rs` строки блока побайтово равны телу
нового модуля; остальные 3 — строки видимости полей `FamilyButtonWrite`. `lib.rs` точно
восстанавливается из базовой версии удалением блока с разделителем и добавлением 6 строк
(`mod family_button_values;` и 5-строчный `pub use family_button_values::{…}`), других удалений и
добавлений в `lib.rs` нет (3 хунка, −442/+6). `git diff --color-moved=zebra` распознаёт 438 из
441 строки блока с обеих сторон; непарные 3 удаления и 3 добавления — строки видимости, ещё 4
добавления — шапка модуля, 6 добавлений — строка `mod` и `pub use` корня, одно непарное удаление —
пустой разделитель. Публичная поверхность сверена по rustdoc, собранному на базе и на ветке:
полный индекс элементов crate `all.html` совпадает побайтово, все **996** общих файлов
`openscl4_models/` совпадают после нормализации только `Source`-ссылок (файл и диапазон строк;
20 страниц отличаются только ими), удалённых страниц нет, новых страниц — **14**: 13
redirect-страниц `openscl4_models/family_button_values/<вид>.<Имя>.html` на
`../../openscl4_models/<вид>.<Имя>.html` (по одной на каждый реэкспортированный публичный элемент:
12 типов и константа `FAMILY_BUTTON_COUNT`) и новая страница исходника
`family_button_values.rs.html`. Новых публичных имён нет, публичные пути прежние. Rustdoc на ветке
выдаёт то же единственное предупреждение `private_intra_doc_links` о `dual_with_peers` (строка
1 010), что и база (строка 1 004; разница в 6 строк — чистый рост корня).

Следующий split по §Ф1 — `ModelError` (на этой ветке строки 4488–4705, 218 строк), затем приватные
функции декодирования, `DeviceState` с impl и `impl ModelDriver` переносятся последними.

## 16. Ф1: одиннадцатый структурный split `models/src/lib.rs` → `model_error.rs`

Одиннадцатый PR фазы Ф1 плана дедупликации («разрезать god-файлы», `Refs #312`), продолжение §6–§15:
чистый структурный раскол `core/crates/models/src/lib.rs` без изменения поведения, публичного API
и данных. Ветка `codex/phase2-model-error-split`, worktree
`D:\OpenSCL4-wt\phase2-model-error-split`, база `26e1e7c9c` (`origin/master` после десятого split,
§15), `CARGO_TARGET_DIR=D:\OpenSCL4-target\phase2-model-error-split`.

Выбран следующий кандидат из §Ф1 плана — `ModelError`, который §15 называл следующим. На этой базе
блок занимает строки 4488–4705 (218 строк): doc-комментарий типа и `pub enum ModelError` из 64
вариантов с `#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]`. Собственных
`impl`-блоков у типа нет: `Display` создаёт derive `thiserror::Error`, а `From<ModelError>` для
ошибок сессии объявлен на их стороне (`#[from]` в `openscl4-session`), поэтому переносится только
enum. `DeviceState` с impl, `impl ModelDriver` и идущая после блока зона приватных функций
декодирования в этот PR не входят.

Блок дословно перенесён в приватный модуль
[`core/crates/models/src/model_error.rs`](../core/crates/models/src/model_error.rs); корень crate
объявляет `mod model_error;` и реэкспортирует тип через `pub use model_error::ModelError;`.
Публичный путь `openscl4_models::ModelError` не изменился; поля, варианты, атрибуты и
doc-комментарии перенесённых строк не менялись ни в одной строке. Шапка модуля — doc-комментарий,
`use crate::SoundMode;` (единственное имя, нужное телу: поле `SoundModeChanged`) и разделители.
Строк видимости не потребовалось: enum и его варианты публичны и в корне, и в приватном модуле, а
подмодули crate (`registry.rs`, `dual_connections.rs`, `a3959.rs` и остальные) уже импортируют
`crate::ModelError`, поэтому их код и doc-ссылки вида
[`ModelError::InvalidDualConnectionsPeer`] резолвятся через корневой реэкспорт без правок.

| Метрика                                                 |                        До |                     После |
| ------------------------------------------------------- | ------------------------: | ------------------------: |
| `core/crates/models/src/lib.rs`, product-строки         |                     5 159 |                     4 942 |
| `core/crates/models/src/lib.rs`, физические строки      |                     6 450 |                     6 233 |
| `core/crates/models/src/model_error.rs`, product-строки |                         — |                       222 |
| `core/crates`, product-строки                           |                    31 557 |                    31 562 |
| `core/crates`, product-файлов / исходных файлов         |                  59 / 125 |                  60 / 126 |
| Максимальный product-файл                               | `models/src/lib.rs` 5 159 | `models/src/lib.rs` 4 942 |

Числа — `python scripts/dedup_metrics.py`. `lib.rs` уменьшился на 217 product-строк: 219 удалённых
физических строк (218 строк блока + 1 пустой разделитель) минус 2 строки чистого роста корня
(`mod model_error;` и `pub use model_error::ModelError;`). Product-строки `core/crates` выросли на
5 = 222 строки нового модуля (218 перенесённых + 4 строки шапки) + 2 строки корня − 219 удалённых,
а не новый код. Порог 1 500 product-строк `lib.rs` пока превышает (4 942): сплит рассчитан на
несколько PR.

Гейт на ветке (все шаги зелёные, логи в `D:\OpenSCL4-target\phase2-model-error-split\gate`):

- `cargo fmt --all --check` — exit 0;
- `cargo test --locked -p openscl4-models -p openscl4-session` — **1 391 passed, 0 failed**, ровно
  столько же, сколько на базе (тем же прогоном измерено 1 391);
- `cargo test --locked -p openscq30-lib -p openscq30-desktop` — **891 passed, 0 failed, 2 ignored**
  (doctests), столько же, сколько на базе (891 + 2);
- `cargo clippy --locked -p openscl4-models --all-targets -- -D warnings` — 0 предупреждений;
  `cargo clippy --locked -p openscq30-lib -p openscq30-desktop -p openscq30-android --all-targets
-- -D warnings` — 0 предупреждений;
- `cargo build --locked -p openscq30-desktop --bin openscl4` — exit 0;
- `cargo test --locked -p openscl4-transport-mock` — exit 0, 8 тестов: путь
  `openscl4_models::ModelError` резолвится из другого crate;
- `python -m unittest discover -s scripts/tests -v` — **113 тестов**, exit 0;
- `python scripts/model_parity_surfaces.py --check` — **green**, exit 0: матрица и реестр
  исключений не менялись (3403/3403);
- `prettier --check --end-of-line auto README.md README.ru.md CHANGELOG.md docs/*.md
tools/soundcore-device-faker/README.md desktop/ui/*.md .agents/skills/*/SKILL.md` — OK.

Неизменность доказана поимённо: все 218 удалённых из `lib.rs` строк блока побайтово равны телу
нового модуля, строк видимости и doc-ссылок в блоке нет. `lib.rs` точно восстанавливается из
базовой версии удалением блока с разделителем и добавлением 2 строк (`mod model_error;` и
`pub use model_error::ModelError;`), других удалений и добавлений в `lib.rs` нет (3 хунка,
−219/+2). `git diff --color-moved=zebra` распознаёт 218 из 218 строк блока с обеих сторон;
непарное удаление одно — пустой разделитель, 6 добавлений — 2 строки корня и 4 строки шапки
модуля.

Публичная поверхность сверена по rustdoc, собранному на базе и на ветке: полный индекс элементов
crate `all.html` совпадает побайтово, все **1 009** общих файлов `openscl4_models/` совпадают после
нормализации только `Source`-ссылок (файл и диапазон строк; 1 002 из них совпадают побайтово,
7 отличаются только этими ссылками). Удалённых страниц нет, новая одна: redirect-страница
`model_error/enum.ModelError.html` на `../../openscl4_models/enum.ModelError.html`; в `src/`
добавилась страница исходника `model_error.rs.html` (48 общих страниц исходников). Новых публичных
имён нет, публичные пути прежние. Rustdoc на ветке выдаёт то же единственное предупреждение
`private_intra_doc_links` о `dual_with_peers` (строка 1 012), что и база (строка 1 010; разница в
2 строки — чистый рост корня).

Следующий split по §Ф1 — зона crate-приватных функций декодирования после `ModelError` (на этой
ветке строки 4487–4941, 455 строк): `decode_extended_sound_modes`, helper-функции A3954/A3953/A3957,
`RedactedSerial` с `impl`, `optional_bool`, `battery_charging`, `host_device` и `battery_percent`;
`DeviceState` с impl и `impl ModelDriver` переносятся последними.

## 17. Ф1: двенадцатый структурный split `models/src/lib.rs` → `decode_helpers.rs`

Двенадцатый PR фазы Ф1 плана дедупликации («разрезать god-файлы», `Refs #312`), продолжение §6–§16:
чистый структурный раскол `core/crates/models/src/lib.rs` без изменения поведения, публичного API
и данных. Ветка `codex/phase2-decode-split`, worktree `D:\OpenSCL4-wt\phase2-decode-split`, база
`d52c90796` (`origin/master` после одиннадцатого split, §16),
`CARGO_TARGET_DIR=D:\OpenSCL4-target\phase2-decode-split`.

Выбран следующий кандидат из §Ф1 плана — зона crate-приватных функций декодирования после
`ModelError`. Диапазон уточнён по P3 ревью #388: на этой базе блок занимает строки 4490–4941
(452 строки), а не 4487–4941 (455 строк) из §16 — прежняя оценка прихватывала пустой разделитель и
`}` предыдущей функции. Блок: 22 функции (`decode_extended_sound_modes`; A3954 —
`a3954_equalizer_channels`, `a3954_equalizer_preset`, `a3954_equalizer_channel`,
`a3954_auto_power_off`, `a3954_limit_high_volume`, `a3954_spatial_audio_mode_wire`,
`a3954_spatial_audio_mode`, `a3954_spatial_audio_music_mode`, `a3954_spatial_audio`,
`a3954_spatial_audio_enable_command`, `a3954_equalizer_write_body`,
`a3954_spatial_audio_disable_body`, `a3954_state_serial_is_recognized`; A3953/A3957 —
`a3953_buttons` и `a3957_buttons`; `a3954_button_actions` и `a3954_buttons`; `optional_bool`,
`battery_charging`, `host_device` и `battery_percent`), константа `LIBERTY_PRESS_BUTTONS` и
структура `RedactedSerial` с тремя `impl`-блоками (inherent, `Display`, `Debug`) — 24 элемента.
`DeviceState` с impl, `impl ModelDriver` и тесты корня в этот PR не входят.

Блок дословно перенесён в приватный модуль
[`core/crates/models/src/decode_helpers.rs`](../core/crates/models/src/decode_helpers.rs); корень
crate объявляет `mod decode_helpers;` и импортирует 17 имён через `use decode_helpers::{…}`, чтобы
прежние пути `crate::<helper>` у соседних модулей (`a3004`, `a3027`, …, `d1301`, `dual.rs`,
`registry.rs`) и вызовы `super::decode_extended_sound_modes` резолвились без правок их кода;
тестовый модуль корня импортирует `a3954_button_actions` напрямую. Публичных путей и имён не
добавилось: модуль приватный. Шапка модуля — doc-комментарий, `use std::fmt;`, 14-строчный
`use crate::{…}` и разделители: 19 строк.

Строк видимости 22. Пять элементов были `pub(crate)` и стали `pub` (`a3954_equalizer_channels`,
`a3954_spatial_audio_mode_wire`, `optional_bool`, `battery_charging`, `host_device`); тринадцать
приватных функций и `RedactedSerial` стали `pub`, три метода `RedactedSerial` (`parse`,
`identifies`, `starts_with`) — `pub(crate)`. Для элемента приватного модуля clippy
`redundant_pub_crate` требует `pub` вместо `pub(crate)` (тот же приём, что в §6–§7 и §14), а
родительский модуль не видит приватные элементы дочернего; эффективная видимость осталась
crate-приватной, публичных имён это не добавляет — модуль приватный, в rustdoc его `pub`-элементы
не попадают. `SettingId`, его хеши и сериализация не затронуты.

| Метрика                                                    |                        До |                     После |
| ---------------------------------------------------------- | ------------------------: | ------------------------: |
| `core/crates/models/src/lib.rs`, product-строки            |                     4 942 |                     4 495 |
| `core/crates/models/src/lib.rs`, физические строки         |                     6 233 |                     5 788 |
| `core/crates/models/src/decode_helpers.rs`, product-строки |                         — |                       471 |
| `core/crates`, product-строки                              |                    31 562 |                    31 586 |
| `core/crates`, product-файлов / исходных файлов            |                  60 / 126 |                  61 / 127 |
| Максимальный product-файл                                  | `models/src/lib.rs` 4 942 | `models/src/lib.rs` 4 495 |

Числа — `python scripts/dedup_metrics.py`. `lib.rs` уменьшился на 447 product-строк: 455 удалённых
(452 строки блока + пустой разделитель + `use std::fmt;` + пустая строка, которую rustfmt слил с
соседней) минус 8 добавленных product-строк (`mod decode_helpers;` и 7-строчный
`use decode_helpers::{…}`); ещё 2 добавленные строки — test-only импорт в тестовом модуле, в
product они не входят. Физически `lib.rs` уменьшился на 445 строк. Product-строки `core/crates`
выросли на 24 = 471 строка нового модуля (452 перенесённые + 19 строк шапки) + 8 строк корня −
455 удалённых, а не новый код. Порог 1 500 product-строк `lib.rs` пока превышает (4 495): сплит
рассчитан на несколько PR.

Гейт на ветке (все шаги зелёные, логи в `D:\OpenSCL4-target\phase2-decode-split\gate`):

- `cargo fmt --all --check` — exit 0;
- `cargo test --locked -p openscl4-models -p openscl4-session` — **1 391 passed, 0 failed**, ровно
  столько же, сколько на базе (1 391, тем же прогоном до изменения);
- `cargo test --locked -p openscq30-lib -p openscq30-desktop` — **891 passed, 0 failed, 2 ignored**
  (doctests), столько же, сколько на базе (891 + 2);
- `cargo clippy --locked -p openscl4-models --all-targets -- -D warnings` — 0 предупреждений;
  `cargo clippy --locked -p openscq30-lib -p openscq30-desktop -p openscq30-android --all-targets
-- -D warnings` — 0 предупреждений;
- `cargo build --locked -p openscq30-desktop --bin openscl4` — exit 0;
- `cargo test --locked -p openscl4-transport-mock` — exit 0, 8 тестов: публичная поверхность
  `openscl4_models` резолвится из другого crate без изменений;
- `python -m unittest discover -s scripts/tests -v` — **113 тестов**, exit 0;
- `python scripts/model_parity_surfaces.py --check` — **green**, exit 0: матрица и реестр
  исключений не менялись (3403/3403);
- `prettier --check --end-of-line auto README.md README.ru.md CHANGELOG.md docs/*.md
tools/soundcore-device-faker/README.md desktop/ui/*.md .agents/skills/*/SKILL.md` — OK.

Неизменность доказана поимённо: 430 из 452 удалённых из `lib.rs` строк блока побайтово равны телу
нового модуля; остальные 22 — строки видимости выше. `lib.rs` точно восстанавливается из базовой
версии удалением блока с разделителем и `use std::fmt;` с пустой строкой, добавлением 8 строк
(`mod decode_helpers;` и 7-строчный `use decode_helpers::{…}`) и 2 test-only строк (пустая строка и
`use crate::decode_helpers::a3954_button_actions;`), других удалений и добавлений нет (4 хунка,
−455/+10). `git diff --color-moved=zebra` распознаёт 430 строк с каждой стороны; непарные 22
удаления и 22 добавления — строки видимости, ещё 19 добавлений — шапка модуля, 8 — `mod`/`use`
корня, 2 — test-only импорт; непарных удалений 3 — пустой разделитель, `use std::fmt;` и пустая
строка после него.

Публичная поверхность сверена по rustdoc, собранному на базе и на ветке: полный индекс элементов
crate `all.html` совпадает побайтово; набор страниц тот же (1 010 файлов `openscl4_models/`, 0
удалённых и 0 новых), 1 004 файла совпадают побайтово, а 6 отличаются только `Source`-ссылками на
`lib.rs` (сдвиг диапазонов строк): `constant.LEGACY_CUSTOM_PRESET_ID.html`, `enum.ModelDriver.html`,
`struct.DeviceState.html`, `type.WireRequest.html`, `type.WireRequests.html` и `index.html`; после
нормализации одних этих ссылок совпадают все 1 010. Новых страниц нет: приватный модуль не
содержит документированных публичных элементов, поэтому rustdoc не создаёт ни redirect-страниц,
ни страницы исходника `decode_helpers.rs.html`. Новых публичных имён нет, публичные пути прежние.
Rustdoc на ветке выдаёт то же единственное предупреждение `private_intra_doc_links` о
`dual_with_peers` (строка 1 018), что и база (строка 1 012; разница в 6 строк — чистый рост корня
от `mod`/`use`).

Следующий split по §Ф1 — `impl ModelDriver` (на этой ветке строки 318–2427, 2 110 строк) в
`driver.rs`, где уже лежит enum `ModelDriver`; затем `DeviceState` с impl (2428–4494, 2 067 строк)
в отдельный модуль. Это последние два крупных блока плана: после них `lib.rs` — корень, импорты и
тесты.

## 18. Ф1: тринадцатый структурный split `models/src/lib.rs` → `driver.rs`

Тринадцатый PR фазы Ф1 плана дедупликации («разрезать god-файлы», `Refs #312`), продолжение §6–§17:
чистый структурный раскол `core/crates/models/src/lib.rs` без изменения поведения, публичного API
и данных. Ветка `codex/phase2-driver-impl-split`, worktree `D:\OpenSCL4-wt\phase2-driver-impl-split`,
база `dea458883` (`origin/master` после двенадцатого split, §17),
`CARGO_TARGET_DIR=D:\OpenSCL4-target\phase2-driver-impl-split`.

Выбран следующий кандидат из §Ф1 плана — весь `impl ModelDriver`, который §17 называл следующим.
Диапазон уточнён по P3 ревью #389: на этой базе блок занимает строки 318–2424 (2 107 строк), а не
318–2427 (2 110 строк) из §17 — прежняя оценка прихватывала пустой разделитель и doc-комментарий
`DeviceState`. Блок: 61 метод (60 `pub` и один приватный помощник `decode_a3954_state`); атрибутов,
связанных констант и типов в нём нет. Перед блоком — `type WireRequests` (316), после — пустой
разделитель (2425) и `DeviceState` (2426): они в этот PR не входят.

Блок дословно перенесён в уже существующий приватный модуль
[`core/crates/models/src/driver.rs`](../core/crates/models/src/driver.rs), рядом с `enum ModelDriver`,
который лежит там с §8; корень crate уже объявляет `mod driver;` и `pub use driver::ModelDriver;` —
эти строки не менялись. Шапка модуля — прежний doc-комментарий, 24-строчный `use crate::{…}`
(76 имён и 35 модулей: константы, типы, helper-функции, таблицы действий и модули семейств) и два
пустых разделителя — 26 добавленных строк. Строк видимости нет: 60 публичных методов остались `pub`,
приватный `decode_a3954_state` остался приватным (его вызывают только методы перенесённого impl,
вне блока вызовов нет). Эффективная видимость помощника сузилась с крейта до модуля `driver`, но
новых публичных имён это не добавляет: модуль приватный, в rustdoc его `pub`-элементы не попадают.
Импорты корня менять не пришлось: все прежние `use`/`pub use` по-прежнему используются остатком
`lib.rs`, поэтому хунк `lib.rs` — чистое удаление.

Единственное изменение вне двух файлов crate — исходные ссылки parity-метаданных на переехавшие
символы: `docs/model-parity-1.2.json` и `scripts/tests/test_model_parity.py` теперь цитируют
`core/crates/models/src/driver.rs::equalizer_is_writable` (было `lib.rs::…`), а
`docs/model-parity-fill-a3954.md` называет `driver.rs` для `decode_a3954_state`. Сама матрица не
менялась: `--check` остаётся зелёным, 3 403/3 403 (3 231 `verified`, 172 `exception`).

| Метрика                                            |                        До |                          После |
| -------------------------------------------------- | ------------------------: | -----------------------------: |
| `core/crates/models/src/lib.rs`, product-строки    |                     4 495 |                          2 387 |
| `core/crates/models/src/lib.rs`, физические строки |                     5 788 |                          3 680 |
| `core/crates/models/src/driver.rs`, product-строки |                        86 |                          2 219 |
| `core/crates`, product-строки                      |                    31 586 |                         31 611 |
| `core/crates`, product-файлов / исходных файлов    |                  61 / 127 |                       61 / 127 |
| Максимальный product-файл                          | `models/src/lib.rs` 4 495 | `session/src/machine.rs` 3 739 |

Числа — `python scripts/dedup_metrics.py`. `lib.rs` уменьшился на 2 108 product-строк: 2 107 строк
блока и пустой разделитель; добавленных строк в `lib.rs` нет. `driver.rs` вырос с 86 до 2 219
product-строк: 2 107 перенесённых + 24 строки `use crate::{…}` + 2 пустые строки-разделителя.
Product-строки `core/crates` выросли на 25 = 2 133 добавленных в `driver.rs` − 2 108 удалённых из
`lib.rs`, а не новый код. Порог 1 500 product-строк `lib.rs` пока превышает (2 387); ниже порога он
опустится только после переноса `DeviceState` (2 067 строк), когда в `lib.rs` останутся корень,
импорты и тесты (≈320 строк). При этом `lib.rs` перестал быть самым большим product-файлом:
теперь это `session/src/machine.rs` (3 739).

Гейт на ветке (все шаги зелёные, логи в `D:\OpenSCL4-target\phase2-driver-impl-split\gate`):

- `cargo fmt --all --check` — exit 0;
- `cargo test --locked -p openscl4-models -p openscl4-session` — **1 391 passed, 0 failed**, ровно
  столько же, сколько на базе (1 391 в §17);
- `cargo test --locked -p openscq30-lib -p openscq30-desktop` — **891 passed, 0 failed, 2 ignored**
  (doctests), столько же, сколько на базе (891 + 2 в §17);
- `cargo clippy --locked -p openscl4-models --all-targets -- -D warnings` — 0 предупреждений;
  `cargo clippy --locked -p openscq30-lib -p openscq30-desktop -p openscq30-android --all-targets
-- -D warnings` — 0 предупреждений;
- `cargo build --locked -p openscq30-desktop --bin openscl4` — exit 0;
- `cargo test --locked -p openscl4-transport-mock` — exit 0, 8 тестов: публичная поверхность
  `openscl4_models` резолвится из другого crate без изменений;
- `python -m unittest discover -s scripts/tests -v` — **113 тестов**, exit 0;
- `python scripts/model_parity_surfaces.py --check` — **green**, exit 0: матрица и реестр
  исключений не менялись (3 403/3 403);
- `prettier --check --end-of-line auto README.md README.ru.md CHANGELOG.md docs/*.md
tools/soundcore-device-faker/README.md desktop/ui/*.md .agents/skills/*/SKILL.md` — OK.

Неизменность доказана поимённо: все 2 107 строк блока побайтово равны телу нового модуля; `lib.rs`
точно восстанавливается из базовой версии удалением блока с пустым разделителем, других удалений и
добавлений нет (1 хунк, −2 108). `driver.rs` получает только вставки (2 хунка, +2 133): 24 строки
`use crate::{…}` и 2 пустые строки-разделителя, остальное — перенесённый блок; тело enum (84 строки)
и doc-комментарий модуля не менялись. `git diff --color-moved=zebra` распознаёт 2 107 строк с каждой
стороны; из 2 108 удалённых строк непарная одна — пустой разделитель, из 2 133 добавленных непарны
26 (24 строки импорта и 2 пустые строки-разделителя).

Публичная поверхность сверена по rustdoc, собранному на базе и на ветке: набор страниц тот же
(1 010 файлов на базе и на ветке, 0 удалённых и 0 новых); полный индекс элементов crate `all.html`
совпадает побайтово; 1 007 файлов совпадают побайтово, а 3 отличаются только `Source`-ссылками на
`lib.rs`/`driver.rs` (сдвиг диапазонов строк): `enum.ModelDriver.html`, `index.html` и
`struct.DeviceState.html`; после нормализации одних этих ссылок совпадают все 1 010. Новых публичных
имён нет, публичные пути прежние. Rustdoc на ветке выдаёт то же единственное предупреждение
`private_intra_doc_links` о `dual_with_peers`, что и база, но теперь с адресом `driver.rs:813:11`
(было `lib.rs:1018:11`).

Следующий split по §Ф1 — `DeviceState` со своим impl (на этой ветке строки 320–2386, 2 067 строк)
в отдельный модуль; после него `lib.rs` — корень, импорты и тесты.

## 19. Ф1: четырнадцатый структурный split `models/src/lib.rs` → `device_state.rs`

Четырнадцатый и последний крупный PR фазы Ф1 плана дедупликации («разрезать god-файлы», `Refs #312`),
продолжение §6–§18: чистый структурный раскол `core/crates/models/src/lib.rs` без изменения поведения,
публичного API и данных. Ветка `codex/phase2-device-state-split`, worktree
`D:\OpenSCL4-wt\phase2-device-state-split`, база `3623de08b` (`origin/master` после тринадцатого split,
§18), `CARGO_TARGET_DIR=D:\OpenSCL4-target\phase2-device-state-split\check`.

Выбран следующий кандидат из §Ф1 плана — `DeviceState` с impl, который §18 назвал следующим и последним
крупным блоком. Диапазон уточнён по файлу: блок занимает строки 318–2386 (2 069 строк): doc-комментарий
(318), `#[derive]` (319), `pub struct DeviceState` (320–437), `impl DeviceState` (438–1961) и три
помощника (эффективно crate-приватные) `band_byte`, `band_gain`, `apply_drc` (1962–2386). §18 оценивал 320–2386
(2 067 строк) — прежняя оценка не считала doc-комментарий и `#[derive]` структуры. Перед блоком —
`type WireRequests` (316) и пустой разделитель (317); после — пустой разделитель (2387) и
`#[cfg(test)] mod tests` (2388), которые в этот PR не входят.

Блок дословно перенесён в новый приватный модуль
[`core/crates/models/src/device_state.rs`](../core/crates/models/src/device_state.rs). Корень crate
получил три строки: объявление `mod device_state;` (рядом с `mod decode_helpers;`),
`pub use device_state::DeviceState;` (рядом с `pub use driver::ModelDriver;`) и приватный реэкспорт
`use device_state::{apply_drc, band_byte, band_gain};` — три помощника вызываются другими модулями
crate по пути `crate::apply_drc`/`crate::band_byte`/`crate::band_gain`, и этот реэкспорт сохраняет
пути без правки вызовов. Шапка модуля — 1 строка doc-комментария, 21-строчный `use crate::{…}`
(93 имени: константы, типы, helper-функции, таблицы действий и модули семейств) и два пустых
разделителя — 24 добавленные строки.

Строк видимости четыре. Поле `sound_mode_controls` было приватным в корне crate (то есть видимым
всему crate, ведь все модули — потомки корня) и стало `pub(crate)`: 27 конструкторов `DeviceState`
в модулях семейств и декодерах и чтение поля в `a3957` требуют его. Три помощника `band_byte`,
`band_gain`, `apply_drc` были `pub(crate) fn` в корне и стали `pub fn` в приватном модуле — этого
требует `clippy::redundant_pub_crate` для `pub(crate)` внутри приватного модуля. Эффективная
видимость в обоих случаях не меняется: модуль приватный, новые имена в rustdoc не попадают,
публичных имён не добавляется.

| Метрика                                                  |                             До |                          После |
| -------------------------------------------------------- | -----------------------------: | -----------------------------: |
| `core/crates/models/src/lib.rs`, product-строки          |                          2 387 |                            320 |
| `core/crates/models/src/lib.rs`, физические строки       |                          3 680 |                          1 613 |
| `core/crates/models/src/device_state.rs`, product-строки |                              — |                          2 093 |
| `core/crates`, product-строки                            |                         31 611 |                         31 637 |
| `core/crates`, product-файлов / исходных файлов          |                       61 / 127 |                       62 / 128 |
| Максимальный product-файл                                | `session/src/machine.rs` 3 739 | `session/src/machine.rs` 3 739 |

Числа — `python scripts/dedup_metrics.py`. `lib.rs` уменьшился на 2 067 product-строк: 2 069 строк
блока и пустой разделитель минус 3 добавленные строки. `device_state.rs` — 2 093 product-строки:
2 069 перенесённых + 24 строки шапки. Product-строки `core/crates` выросли на 26 = 2 093 добавленных
в `device_state.rs` + 3 в `lib.rs` − 2 070 удалённых из `lib.rs`, а не новый код.

Порог плана в 1 500 product-строк `lib.rs` теперь **соблюдает: 320**. §18 предсказывал, что ниже
порога файл опустится только после переноса `DeviceState`, — предсказание подтвердилось. Порог
по-прежнему превышают 7 product-файлов: `session/src/machine.rs` 3 739, `lib/src/client/catalog.rs`
2 952, `session/src/command.rs` 2 871, `desktop/src/pilot/app_wiring.rs` 2 701, `models/src/driver.rs`
2 219, `models/src/device_state.rs` 2 093 и `desktop/src/pilot/app_settings.rs` 2 079. Для §Ф1 это
ожидаемо: план называл `DeviceState` последним крупным блоком `lib.rs`; дробление оставшихся файлов —
предмет следующих волн.

Неизменность доказана поимённо: 2 065 из 2 069 строк блока побайтово равны телу нового модуля;
отличаются 4 строки видимости — поле `sound_mode_controls` (приватное → `pub(crate)`) и три
сигнатуры помощников (`pub(crate) fn` → `pub fn`). `lib.rs` точно восстанавливается из базовой
версии удалением блока с пустым разделителем и вставкой трёх строк — проверено отдельным скриптом
сравнения. `git diff --color-moved=zebra` распознаёт 2 065 перенесённых строк с каждой стороны;
из 2 070 удалённых строк `lib.rs` непарны пять — пустой разделитель и четыре прежние строки
видимости; из 2 093 добавленных в `device_state.rs` непарны 28 — 24 строки шапки и четыре новые
строки видимости; в `lib.rs` непарны три добавленные строки.

Публичная поверхность сверена по rustdoc, собранному на базе и на ветке: `all.html` совпадает
побайтово; страниц crate — 1 010 на базе и 1 011 на ветке, причём единственная добавленная —
452-байтовая страница-редирект `device_state/struct.DeviceState.html` для приватного модуля, такой
же служебный артефакт, как `driver/enum.ModelDriver.html` (444 байта) на базе. Из 1 010 общих
страниц 1 005 совпадают побайтово, 5 отличаются только `Source`-ссылками (сдвиг диапазонов строк
`lib.rs`): `struct.DeviceState.html`, `index.html`, `constant.LEGACY_CUSTOM_PRESET_ID.html`,
`type.WireRequest.html`, `type.WireRequests.html`; после нормализации одних только этих ссылок
совпадают все 1 010. Служебные артефакты rustdoc отличаются ожидаемо: добавлена страница
`src/openscl4_models/device_state.rs.html`, изменена `src/openscl4_models/lib.rs.html`; в реестрах
реализаций трейтов у `DeviceState` изменился канонический путь определения
(`device_state::DeviceState`) и длины фрагментов. Rustdoc на ветке выдаёт то же единственное
предупреждение `private_intra_doc_links` о `dual_with_peers` (`driver.rs:813:11`), что и база.

Исходные ссылки parity-метаданных на переехавшие символы обновлены: `docs/model-parity-1.2.json`
теперь цитирует `device_state.rs::ambient_transparency_write_steps` (4 строки) и
`device_state.rs::a3959_submode_writes` (1 строка), было `lib.rs::…`. Ссылки на
`VOICE_PROMPT_FLAG_COMMAND`, `SURROUND_SOUND_COMMAND` и весь `lib.rs` не менялись: эти имена
по-прежнему реэкспортируются или лежат в `lib.rs`. Сама матрица не менялась: `--check` остаётся
зелёным, 3 403/3 403 (3 231 `verified`, 172 `exception`).

Гейт на ветке (все шаги зелёные, логи в `D:\OpenSCL4-target\phase2-device-state-split\gate`):

- `cargo fmt --all --check` — exit 0;
- `cargo test --locked -p openscl4-models -p openscl4-session` — **1 391 passed, 0 failed**, ровно
  столько же, сколько на базе (1 391 в §18);
- `cargo test --locked -p openscq30-lib -p openscq30-desktop` — **891 passed, 0 failed, 2 ignored**
  (doctests), столько же, сколько на базе (891 + 2 в §18);
- `cargo clippy --locked -p openscl4-models --all-targets -- -D warnings` — 0 предупреждений;
  `cargo clippy --locked -p openscq30-lib -p openscq30-desktop -p openscq30-android --all-targets
-- -D warnings` — 0 предупреждений;
- `cargo build --locked -p openscq30-desktop --bin openscl4` — exit 0;
- `cargo test --locked -p openscl4-transport-mock` — exit 0, 8 тестов: публичная поверхность
  `openscl4_models` резолвится из другого crate без изменений;
- `python -m unittest discover -s scripts/tests -v` — **113 тестов**, exit 0;
- `python scripts/model_parity_surfaces.py --check` — **green**, exit 0: матрица и реестр
  исключений не менялись (3 403/3 403);
- `prettier --check --end-of-line auto README.md README.ru.md CHANGELOG.md docs/*.md
tools/soundcore-device-faker/README.md desktop/ui/*.md .agents/skills/*/SKILL.md` — OK.

На этом §Ф1 закрыт: в `lib.rs` остались корень, импорты и тесты — 320 product-строк (1 613
физических), — а весь `DeviceState` с impl и его помощники живут в отдельном модуле.

## 20. Ф2: первый структурный split `session/src/machine.rs` → `machine_types.rs`

Первый PR фазы Ф2 плана дедупликации («разрезать god-файлы», `Refs #312`), продолжение волны
структурных split §6–§19: чистый структурный раскол `core/crates/session/src/machine.rs` без
изменения поведения, публичного API и данных. Ветка `codex/phase2-machine-split`, worktree
`D:\OpenSCL4-wt\phase2-machine-split`, база `5cf2ea1a2` (`origin/master` после §19, PR #391),
`CARGO_TARGET_DIR=D:\OpenSCL4-target\phase2-machine-split\check`.

§19 закрыла `models/src/lib.rs`; самым большим product-файлом после неё остался
`core/crates/session/src/machine.rs` (3 739 product-строк, 5 812 физических). Первым срезом взят
связный верхний блок типов, который стоит до `SessionMachine`: `ReconnectPolicy`…`SyncExtras`,
строки 66–633 (568 строк). Это 24 объявления (`ReconnectPolicy`, `ConnectionState`,
`UnidentifiedState`, `UnidentifiedReason`, `SessionView`, `QueuedCommand`, `Input`, `Effect`,
`WriteStage`, `PendingEq`, `PeerSync`, `PeerSyncCompletion`, `PeerActionStart`, `PeerActionKind`,
`PeerAction`, `ActiveWrite`, `AuxRequest`, `AuxRead`, `AuxExpected`, `AuxStage`, `ActiveAux`,
`ActiveProbe`, `Recovery`, `SyncExtras`) и пять их inline-`impl` (`ConnectionState::is_terminal`,
`QueuedCommand::expires_at`, `Effect::request`/`Effect::read`, три метода `ActiveWrite`, четыре
метода `AuxRequest`). Перед блоком — константы, после — пустой разделитель (634), doc-комментарий
и `pub struct SessionMachine` (635–637), которые в PR не входят; `impl SessionMachine`, помощники
и тесты остаются в `machine.rs` дословно.

Блок дословно перенесён в новый приватный модуль
[`core/crates/session/src/machine_types.rs`](../core/crates/session/src/machine_types.rs). Корень
crate получил одну строку — объявление `mod machine_types;` рядом с `mod machine;`. Шапка модуля —
1 строка doc-комментария, импорты (40 имён: 2 из `std`, 22 типа и модуля `d1301` из
`openscl4_models`, 3 из `openscl4_protocol`, `ProbeId` из `openscl4_diagnostics`, 10 из `crate` и
две константы из `crate::machine`) и пустые разделители — 22 строки; итого 590 product-строк.
В `machine.rs` добавлен реэкспорт `pub use crate::machine_types::{…}` (24 имени) — он сохраняет
прежние пути
`crate::machine::Effect`/`Input`/`QueuedCommand`, которыми пользуется `runner.rs`, поэтому
`runner.rs` не менялся; `lib.rs` по-прежнему реэкспортирует публичную пятёрку через `machine`.

Строк видимости 85, и все они — только расширение видимости внутри приватного модуля: 16
объявлений (`struct`/`enum`) стали `pub`, 10 методов — `pub`, 59 полей восьми приватных структур —
`pub`. Иначе нельзя: тип, объявленный в соседнем модуле, не видит приватных полей и методов, а
`machine.rs` конструирует эти структуры целиком, читает поля и вызывает методы. Модуль
`machine_types` приватный, поэтому эффективная видимость не выходит за crate: новых публичных
имён нет, rustdoc их не показывает. Две константы, нужные перенесённым `impl`, — `SEND_TIMEOUT` и
`QUEUE_TIMEOUT` — стали `pub` по той же причине (тоже приватный модуль). Тесты `machine.rs` видят
`QuickPresetValues` и `EqualizerSetting` через `use super::*`; их прежнее единственное product-место
ушло в новый модуль, поэтому в `machine.rs` они импортируются под `#[cfg(test)]`.

| Метрика                                           |                             До |                          После |
| ------------------------------------------------- | -----------------------------: | -----------------------------: |
| `session/src/machine.rs`, product-строки          |                          3 739 |                          3 175 |
| `session/src/machine.rs`, физические строки       |                          5 812 |                          5 252 |
| `session/src/machine_types.rs`, product-строки    |                              — |                            590 |
| `session/src/machine_types.rs`, физические строки |                              — |                            590 |
| `core/crates`, product-строки                     |                         31 637 |                         31 664 |
| `core/crates`, product-файлов / исходных файлов   |                       62 / 128 |                       63 / 129 |
| Максимальный product-файл                         | `session/src/machine.rs` 3 739 | `session/src/machine.rs` 3 175 |

Числа — `python scripts/dedup_metrics.py`. `machine.rs` уменьшился на 564 product-строки: ушли 568
строк блока, пустой разделитель и три строки урезанных импортов, добавились шесть строк реэкспорта
и два комментария к `#[cfg(test)]`-импортам, четыре строки которых счётчик относит к тестовым.
`machine_types.rs` — 590 product-строк: 568 перенесённых + 22 строки шапки.

Неизменность доказана поимённо: 483 из 568 строк блока побайтово равны телу нового модуля;
отличаются 85 строк — те самые добавления `pub `, других отличий нет (проверено скриптом сравнения
по строкам). Хвост `machine.rs` от doc-комментария `SessionMachine` до конца файла (5 178 строк,
включая тесты — 2 073 строки) побайтово равен базе; изменена только шапка файла: урезанные импорты,
реэкспорт и две константы. `git diff --color-moved=zebra` распознаёт 476 перенесённых строк с
каждой стороны; остальные 7 из 483 — короткие строки-дубликаты (`}`, пустая строка,
`#[derive(Clone, Copy)]`), которые эвристика спаривает с такими же строками шапки.

Публичная поверхность сверена по rustdoc, собранному на базе и на ветке: файлов 116 и там, и там,
`all.html` совпадает побайтово; из 116 страниц 102 совпадают побайтово, а 9 отличаются только
`Source`-ссылками (`machine.rs` → `machine_types.rs`, сдвиг строк `lib.rs` на +1): `index.html`,
`enum.ConnectionState.html`, `enum.ReconnectPolicy.html`, `enum.UnidentifiedReason.html`,
`struct.SessionView.html`, `struct.UnidentifiedState.html`, `enum.IoStage.html`, `enum.SessionError.html`,
`enum.SessionEvent.html`. Оставшиеся 5 файлов — 464-байтовые страницы-редиректы для публичных
имён приватного модуля: на базе они лежат в `machine/`, на ветке — в `machine_types/`, цель
редиректа одна и та же публичная страница. Такой же служебный артефакт — `driver/enum.ModelDriver.html`
на базе. Новых публичных имён и сигнатур нет; rustdoc на обеих ревизиях без предупреждений.

`docs/model-parity-1.2.json` не менялся: ссылок на `machine.rs` в матрице нет, `--check` остаётся
зелёным (3 403/3 403: 3 231 `verified`, 172 `exception`).

Гейт на ветке (все шаги зелёные, логи в `D:\OpenSCL4-target\phase2-machine-split\gate`):

- `cargo fmt --all --check` — exit 0;
- `cargo test --locked -p openscl4-models -p openscl4-session` — **1 391 passed, 0 failed**, ровно
  столько же, сколько на базе (1 391 в §19);
- `cargo test --locked -p openscq30-lib -p openscq30-desktop` — **891 passed, 0 failed, 2 ignored**
  (doctests), столько же, сколько на базе (891 + 2 в §19);
- `cargo clippy --locked -p openscl4-session --all-targets -- -D warnings`,
  `cargo clippy --locked -p openscl4-models --all-targets -- -D warnings` и
  `cargo clippy --locked -p openscq30-lib -p openscq30-desktop -p openscq30-android --all-targets
-- -D warnings` — 0 предупреждений;
- `cargo build --locked -p openscq30-desktop --bin openscl4` — exit 0;
- `python -m unittest discover -s scripts/tests -v` — **113 тестов**, exit 0;
- `python scripts/model_parity_surfaces.py --check` — **green**, exit 0.

Порог плана в 1 500 product-строк по-прежнему превышают те же 7 product-файлов:
`session/src/machine.rs` 3 175, `lib/src/client/catalog.rs` 2 952, `session/src/command.rs` 2 871,
`desktop/src/pilot/app_wiring.rs` 2 701, `models/src/driver.rs` 2 219, `models/src/device_state.rs`
2 093 и `desktop/src/pilot/app_settings.rs` 2 079. `machine.rs` после первого среза всё ещё выше
порога: перенесён только блок типов.

Следующий кандидат по §Ф2 — `impl SessionMachine` (на этой ветке строки 124–2781, 2 658 строк) в
отдельный модуль; после него `machine.rs` — шапка, `SessionMachine` (48 строк), пять помощников
(396 строк) и тесты: около 517 product-строк, то есть ниже порога.

## 21. Ф2: второй структурный split `session/src/machine.rs` → `machine_impl.rs`

Второй PR фазы Ф2 плана дедупликации («разрезать god-файлы», `Refs #312`), продолжение
структурных split §6–§20: чистый структурный раскол `core/crates/session/src/machine.rs` без
изменения поведения, публичного API и данных. Ветка `codex/phase2-machine-impl-split`, worktree
`D:\OpenSCL4-wt\phase2-machine-impl-split`, база `5aedfd105` (`origin/master` после §20, PR #392),
`CARGO_TARGET_DIR=D:\OpenSCL4-target\phase2-machine-impl-split\check`.

§20 оставила `machine.rs` на 3 175 product-строках (5 252 физических) и назвала следующий срез:
весь `impl SessionMachine`. Он и перенесён — строки 124–2781 (2 658 строк), от `impl
SessionMachine {` до его закрывающей `}`. В `machine.rs` остались шапка, doc-комментарий (75–76) и
`pub struct SessionMachine` (77–122), пять помощников и тесты; ни одна строка не разрезана.

Блок дословно перенесён в новый приватный модуль
[`core/crates/session/src/machine_impl.rs`](../core/crates/session/src/machine_impl.rs). Корень
crate получил одну строку — объявление `mod machine_impl;` рядом с `mod machine;`. Шапка модуля —
одна строка doc-комментария, импорты (85 имён: 3 из `std`, 2 из `openscl4_diagnostics`, 20 из
`openscl4_models`, 4 из `openscl4_protocol`, `TransportError` из `openscl4_transport`, 44 из
`crate::machine` — 24 типа, 14 констант, пять помощников и `SessionMachine` — и 11 из `crate`) и
пустые разделители — 32 строки; итого 2 690 product-строк.

Строк видимости 40, и все они — только расширение видимости внутри приватных модулей: 12 констант
(`CONNECT_TIMEOUT`…`PEER_ACTION_POLL_INTERVAL`) и пять помощников стали `pub`, 23 поля
`SessionMachine` — `pub`. Иначе нельзя: `impl` в соседнем модуле не видит приватные поля, константы
и помощники `machine.rs`. Три константы (`SEND_TIMEOUT`, `QUEUE_TIMEOUT`, `CLOSE_TIMEOUT`) уже были
`pub` и не менялись. Модуль `machine` приватный, поэтому эффективная видимость не выходит за crate:
новых публичных имён нет, rustdoc их не показывает.

Шапка `machine.rs` переписана: product-импорты урезаны до того, что осталось у полей и помощников, а
имена, которые были нужны только перенесённому `impl` (команды `DUAL_CONNECTIONS_*`,
`IDENTITY_COMMAND`, `LDAC_STATE_COMMAND`, `STATE_COMMAND`, `PeerId`, `Direction`, `Frame`,
`CommandOutcome`, `SessionCommand`), импортируются под `#[cfg(test)]`: тесты видят их через
`use super::*`. Реэкспорт `pub use crate::machine_types::{…}` (24 имени) не менялся — он сохраняет
прежние пути `crate::machine::Effect`/`Input`/`QueuedCommand`, которыми пользуются `runner.rs` и
перенесённый `impl`.

| Метрика                                          |                             До |                          После |
| ------------------------------------------------ | -----------------------------: | -----------------------------: |
| `session/src/machine.rs`, product-строки         |                          3 175 |                            507 |
| `session/src/machine.rs`, физические строки      |                          5 252 |                          2 590 |
| `session/src/machine_impl.rs`, product-строки    |                              — |                          2 690 |
| `session/src/machine_impl.rs`, физические строки |                              — |                          2 690 |
| `core/crates`, product-строки                    |                         31 664 |                         31 687 |
| `core/crates`, product-файлов / исходных файлов  |                       63 / 129 |                       64 / 130 |
| Максимальный product-файл `core/crates`          | `session/src/machine.rs` 3 175 | `session/src/command.rs` 2 871 |

Числа — `python scripts/dedup_metrics.py`. `machine.rs` уменьшился на 2 668 product-строк: 2 658 —
перенесённый impl, 8 — урезанные product-импорты (28 → 20 строк) и 2 — пустые разделители вокруг
ушедшего блока. `machine_impl.rs` — 2 690 product-строк: 2 658 перенесённых + 32 строки шапки. Рост
`core/crates` на 23 строки — это 2 690 нового модуля минус 2 668 у `machine.rs` плюс строка
объявления в `lib.rs`.

Неизменность доказана поимённо (скрипт сравнения по строкам): все 2 658 строк impl побайтово равны
строкам 124–2781 базы; хвост `machine.rs` от doc-комментария `is_link_end` до конца файла (2 470
строк, включая тестовый модуль на 2 073 строки) побайтово равен базе, отличаются только пять строк
`fn` → `pub fn`; блок констант и структуры (90 строк: 40 строк констант, 48 строк структуры и два
пустых разделителя) отличается только 12 `pub const` и 23 `pub` полями. Изменена только шапка
`machine.rs`. `git diff --color-moved=zebra` распознаёт перенос: 2 663 строки помечены перемещёнными
с каждой стороны — 2 657 из 2 658 строк impl (закрывающая `}` спарилась иначе) и шесть одинаковых
строк шапки.

Публичная поверхность сверена по rustdoc, собранному на базе и на ветке: файлов 116 и там, и там;
112 страниц совпадают побайтово, а `enum.IoStage.html`, `enum.SessionError.html`,
`enum.SessionEvent.html` и `index.html` отличаются только `Source`-ссылками на `lib.rs` — сдвиг
строк на +1 из-за объявления `mod machine_impl;`. Других отличий нет: новых публичных имён и
сигнатур нет; rustdoc на обеих ревизиях без предупреждений.

`docs/model-parity-1.2.json` не менялся: ссылок на `machine.rs` в матрице нет, `--check` остаётся
зелёным (3 403/3 403: 3 231 `verified`, 172 `exception`).

Гейт на ветке (все шаги зелёные, логи в `D:\OpenSCL4-target\phase2-machine-impl-split`):

- `cargo fmt --all --check` — exit 0;
- `cargo test --locked -p openscl4-models -p openscl4-session` — **1 391 passed, 0 failed**, ровно
  столько же, сколько на базе (1 391 в §20);
- `cargo test --locked -p openscq30-lib -p openscq30-desktop` — **891 passed, 0 failed, 2 ignored**
  (doctests), столько же, сколько на базе (891 + 2 в §20);
- `cargo clippy --locked -p openscl4-session --all-targets -- -D warnings`,
  `cargo clippy --locked -p openscl4-models --all-targets -- -D warnings` и
  `cargo clippy --locked -p openscq30-lib -p openscq30-desktop -p openscq30-android --all-targets
-- -D warnings` — 0 предупреждений;
- `cargo build --locked -p openscq30-desktop --bin openscl4` — exit 0;
- `python -m unittest discover -s scripts/tests -v` — **113 тестов**, exit 0;
- `python scripts/model_parity_surfaces.py --check` — **green**, exit 0.

Порог плана в 1 500 product-строк по-прежнему превышают семь product-файлов, но `machine.rs` среди
них больше нет: `lib/src/client/catalog.rs` 2 952, `session/src/command.rs` 2 871,
`session/src/machine_impl.rs` 2 690, `desktop/src/pilot/app_wiring.rs` 2 701,
`models/src/driver.rs` 2 219, `models/src/device_state.rs` 2 093 и
`desktop/src/pilot/app_settings.rs` 2 079. `machine.rs` — 507 product-строк (2 590 физических), ниже
порога.

Следующие кандидаты по §Ф2 — `lib/src/client/catalog.rs` (2 952) и `session/src/command.rs` (2 871):
оба ещё выше порога. `machine_impl.rs` — перенесённый `impl`; его дальнейшее деление по фазам
протокола — уже не чистый перенос, а отдельный шаг.

## 22. Ф2: третий структурный split `lib/src/client/catalog.rs` → `catalog/equalizer.rs`

Третий PR фазы Ф2 плана дедупликации («разрезать god-файлы», `Refs #312`), продолжение
структурных split §6–§21: чистый структурный раскол `lib/src/client/catalog.rs` без изменения
поведения, публичного API и данных. Ветка `codex/phase2-catalog-split`, worktree
`D:\OpenSCL4-wt\phase2-catalog-split`, база `703a30130` (`origin/master` после §21, PR #393),
`CARGO_TARGET_DIR=D:\OpenSCL4-target\phase2-catalog-split\check`.

§21 назвала следующие кандидаты — `catalog.rs` (2 952 product-строки) и `session/src/command.rs`
(2 871). Первым срезом `catalog.rs` взят связный EQ/profile-блок, строки 1343–1579 (237 строк):
doc-комментарий и `pub fn equalizer_bands`, публичные `local_profiles_available`,
`profile_constraints`, `visible_curve` и 14 приватных помощников — `equalizer_scale`, `user_curve`,
`state_curve`, `custom_preset_id`, `export_profiles_json`, `current_custom_profile`,
`normalized_profile_curve`, `custom_equalizer_profile_setting`, `custom_profile_writable`,
`custom_curve_writable`, `custom_curve`, `preset_table`, `preset_equalizer_profile_setting`,
`preset_equalizer_profile`. Перед блоком — `impl std::error::Error for CommandTranslationError` и
пустой разделитель (1341–1342); после — пустой разделитель (1580) и alarm/auto-stop-помощники
`targeted_setting`/`targeted_command` (1581–1736), которые в PR не входят. `Command`, `LocalWrite`,
`CommandTranslationError` и константы `NINE_BAND_HZ`/`CUSTOM_PRESET_ID` остаются в `catalog.rs`;
константы модуль импортирует.

Блок дословно перенесён в новый приватный подмодуль
[`lib/src/client/catalog/equalizer.rs`](../lib/src/client/catalog/equalizer.rs): `catalog.rs`
остаётся файлом и получает `mod equalizer;`. Прежние публичные пути сохранены реэкспортом
`pub use equalizer::{equalizer_bands, local_profiles_available, profile_constraints, visible_curve};`,
а девять помощников, которые вызывают `setting()` и `command()`, — приватным
`use equalizer::{…}`. Шапка модуля — одна строка doc-комментария и восемь строк импортов (`std`,
`openscl4_models`, `openscq30_lib::settings`, `super::{CUSTOM_PRESET_ID, CommandTranslationError,
NINE_BAND_HZ, Readout}`). Публичный модуль `client/equalizer.rs` не трогается: в нём живут общие
правила эквалайзера, а перенесённый блок — правила каталога настроек.

Строк видимости девять, и все — расширение видимости внутри приватного подмодуля: девять
помощников стали `pub(super) fn`, потому что `setting()` и `command()` в родителе вызывают их, а
приватные имена подмодуля родителю не видны. Две их сигнатуры rustfmt перенёс на строки
параметров. Модуль приватный, поэтому эффективная видимость не выходит за `client::catalog`:
новых публичных имён нет, rustdoc их не показывает.

| Метрика                                                  |                 До |              После |
| -------------------------------------------------------- | -----------------: | -----------------: |
| `lib/src/client/catalog.rs`, product-строки              |              2 952 |              2 725 |
| `lib/src/client/catalog.rs`, физические строки           |              3 059 |              2 832 |
| `lib/src/client/catalog/equalizer.rs`, product-строки    |                  — |                252 |
| `lib/src/client/catalog/equalizer.rs`, физические строки |                  — |                252 |
| `lib`, product-строки                                    |             50 128 |             50 153 |
| `lib`, product-файлов / исходных файлов                  |          517 / 521 |          518 / 522 |
| Всего, product-строки                                    |            105 398 |            105 423 |
| Максимальный product-файл `lib`                          | `catalog.rs` 2 952 | `catalog.rs` 2 725 |

Числа — `python scripts/dedup_metrics.py`. `catalog.rs` уменьшился на 227 product-строк: 238
удалённых (237 строк блока и пустой разделитель) и 11 добавленных (строка `mod equalizer;`, две
реэкспортные группы после rustfmt и пустой разделитель). `catalog/equalizer.rs` — 252
product-строки: 237 перенесённых, шесть добавленных переносом двух сигнатур и девять строк шапки.
`lib` вырос на 25 строк = 252 в новом модуле − 227 в `catalog.rs`, а не на новый код.

Неизменность доказана поимённо: 228 из 237 строк блока побайтово равны телу нового модуля;
отличаются девять строк сигнатур — семь получили только префикс `pub(super) `, а две rustfmt
перенёс на три строки параметров (восемь строк вместо двух). Других отличий нет. Скрипт сравнения
восстанавливает базовый `catalog.rs` побайтово: убрать реэкспортные строки, вернуть два имени в
импорт `openscl4_models`, вставить блок с разделителем и прогнать rustfmt — все 3 059 строк
совпадают с базой. `git diff --color-moved=zebra` распознаёт 228 перенесённых строк с каждой
стороны; из 246 удалённых строк `catalog.rs` непарны 18 — восемь строк импорта, девять сигнатур и
пустой разделитель; из 271 добавленной непарны 43 — 19 в `catalog.rs` (11 строк обвязки и восемь
строк импорта) и 24 в новом модуле (15 строк сигнатур и девять строк шапки).

Публичная поверхность сверена по rustdoc, собранному на базе и на ветке: страниц crate 292 на базе
и 296 на ветке; `all.html` совпадает побайтово; 277 из 292 общих страниц совпадают побайтово, 15
отличаются только `Source`-ссылками — у четырёх перенесённых публичных функций источник теперь
`catalog/equalizer.rs`, у остальных страниц сдвинулись строки `catalog.rs` (+11); после
нормализации одних только этих ссылок совпадают все 292. Четыре добавленные страницы —
520–564-байтовые редиректы `client/catalog/equalizer/fn.*.html` на прежние публичные страницы,
такой же служебный артефакт, как страницы-редиректы приватных модулей в §19–§20. Новых публичных
имён и сигнатур нет; rustdoc на обеих ревизиях без предупреждений.

`docs/model-parity-1.2.json` не менялся: ссылок на `catalog.rs` в матрице нет, `--check` остаётся
зелёным (3 403/3 403: 3 231 `verified`, 172 `exception`).

Гейт на ветке (все шаги зелёные, логи в `D:\OpenSCL4-target\phase2-catalog-split\gate`):

- `cargo fmt --all --check` — exit 0;
- `cargo test --locked -p openscl4-models -p openscl4-session` — **1 391 passed, 0 failed**, ровно
  столько же, сколько на базе (1 391 в §21);
- `cargo test --locked -p openscq30-lib -p openscq30-desktop` — **891 passed, 0 failed, 2 ignored**
  (doctests), столько же, сколько на базе (891 + 2 в §21);
- `cargo clippy --locked -p openscl4-session --all-targets -- -D warnings`,
  `cargo clippy --locked -p openscl4-models --all-targets -- -D warnings` и
  `cargo clippy --locked -p openscq30-lib -p openscq30-desktop -p openscq30-android --all-targets
-- -D warnings` — 0 предупреждений;
- `cargo build --locked -p openscq30-desktop --bin openscl4` — exit 0;
- `python -m unittest discover -s scripts/tests -v` — **113 тестов**, exit 0;
- `python scripts/model_parity_surfaces.py --check` — **green**, exit 0;
- `prettier --check --end-of-line auto docs/dedup-baseline.md` — OK.

Порог плана в 1 500 product-строк `catalog.rs` по-прежнему превышает: после среза — 2 725
product-строк (2 832 физических). Следующий кандидат — продолжение `catalog.rs`: alarm/auto-stop
хелперы `targeted_setting`…`parse_alarm_wake_up_tune` (строки 1354–1606, ≈253 строки) в отдельный
модуль; второй кандидат §Ф2 — `session/src/command.rs` (2 871). Кнопочные, звуковые и световые
хелперы остаются на следующие срезы.

## 23. Ф2: четвёртый структурный split `lib/src/client/catalog.rs` → `catalog/alarms.rs`

Четвёртый PR фазы Ф2 плана дедупликации («разрезать god-файлы», `Refs #312`), продолжение
структурных split §6–§22: чистый структурный раскол `lib/src/client/catalog.rs` без изменения
поведения, публичного API и данных. Ветка `codex/phase2-catalog-alarms-split`, worktree
`D:\OpenSCL4-wt\phase2-catalog-alarms-split`, база `d9cf165a9` (`origin/master` после §22, PR #394),
`CARGO_TARGET_DIR=D:\OpenSCL4-target\phase2-catalog-alarms-split\check`.

§22 назвала следующим кандидатом alarm/auto-stop-хелперы `targeted_setting`…`parse_alarm_wake_up_tune`
(строки 1354–1606, ≈253 строки). Это второй срез `catalog.rs` (первый — §22): взят связный блок
строк 1354–1605 (252 строки) — `targeted_setting`, `targeted_command`, константы `ALARM_DAYS`,
`ALARM_DAY_BITS` и `ALARM_TUNES`, `enum AlarmField` и приватные помощники `alarm_field`,
`alarm_tune_code`, `parse_alarm_wake_up_tune`. Перед блоком — `impl std::error::Error for
CommandTranslationError` (1352) и пустой разделитель (1353); после — пустой разделитель (1606) и
`fn local_command` (1607), которые в PR не входят. `Readout`, `Command`, `LocalWrite`,
`CommandTranslationError`, `MAX_ALARMS` и общие помощники `toggle`/`i32_range`/`select` остаются в
`catalog.rs`; модуль импортирует константу и помощников.

Блок дословно перенесён в новый приватный подмодуль
[`lib/src/client/catalog/alarms.rs`](../lib/src/client/catalog/alarms.rs): `catalog.rs` остаётся
файлом и получает `mod alarms;`. Прежние вызовы сохранены: `setting()` и `command()` в родителе
вызывают два помощника, поэтому родитель получает приватный `use
alarms::{targeted_command, targeted_setting};`, а сами функции — `pub(super) fn`; остальные
перенесённые имена приватны и видны только внутри модуля. Шапка модуля — doc-комментарий, пять строк
импортов (`std`, `openscl4_models`, `openscl4_session`, `openscq30_lib::settings`,
`super::{CommandTranslationError, MAX_ALARMS, Readout, i32_range, select, toggle}`) и четыре пустые
строки, всего 10 строк. Из импорта `openscl4_models` в `catalog.rs` ушли три имени — `AlarmRepeat`,
`AlarmWakeUpTune` и `AutoStopTimerSetting`; `Alarm` остался: на нём объявлено поле `Readout::alarms`.

Строк видимости две, и обе — расширение видимости внутри приватного подмодуля: два помощника стали
`pub(super) fn`, потому что приватные имена подмодуля родителю не видны. Rustfmt сигнатуры не
переносил. Модуль приватный, поэтому эффективная видимость не выходит за `client::catalog`: новых
публичных имён нет, rustdoc их не показывает.

| Метрика                                               |                 До |              После |
| ----------------------------------------------------- | -----------------: | -----------------: |
| `lib/src/client/catalog.rs`, product-строки           |              2 725 |              2 473 |
| `lib/src/client/catalog.rs`, физические строки        |              2 832 |              2 580 |
| `lib/src/client/catalog/alarms.rs`, product-строки    |                  — |                262 |
| `lib/src/client/catalog/alarms.rs`, физические строки |                  — |                262 |
| `lib`, product-строки                                 |             50 153 |             50 163 |
| `lib`, product-файлов / исходных файлов               |          518 / 522 |          519 / 523 |
| Всего, product-строки                                 |            105 423 |            105 433 |
| Максимальный product-файл `lib`                       | `catalog.rs` 2 725 | `catalog.rs` 2 473 |

Числа — `python scripts/dedup_metrics.py`. `catalog.rs` уменьшился на 252 product-строки: 253
удалённых (252 строки блока и пустой разделитель), две добавленные строки обвязки (`mod alarms;` и
приватный `use`) и один удалённый rustfmt-перенос в импорте `openscl4_models`. `catalog/alarms.rs` —
262 product-строки: 252 перенесённые и 10 строк шапки. `lib` вырос на 10 строк = 262 в новом модуле
− 252 в `catalog.rs`, а не на новый код.

Неизменность доказана поимённо: 250 из 252 строк блока побайтово равны телу нового модуля;
отличаются две строки сигнатур — обе получили только префикс `pub(super) `, переносов rustfmt не
добавил. Других отличий нет. Скрипт сравнения восстанавливает базовый `catalog.rs` побайтово: убрать
`mod alarms;` и приватный `use alarms::…`, вернуть импорт `openscl4_models` к базовому виду, вставить
блок с пустым разделителем — все 2 832 строки совпадают с базой. `git diff --color-moved=zebra`
распознаёт 250 перемещённых строк с каждой стороны; из 263 удалённых строк `catalog.rs` непарны 13 —
десять строк импорта, две сигнатуры и пустой разделитель; из 273 добавленных непарны 23 — девять
строк того же импорта, `mod alarms;`, приватный `use`, десять строк шапки и две сигнатуры.

Публичная поверхность сверена по rustdoc, собранному на базе и на ветке: 296 страниц элементов на
обеих ревизиях, `all.html` совпадает побайтово; 285 из 296 общих страниц совпадают побайтово, 11
отличаются только `Source`-ссылками — у страниц с кодом до точки вставки номера строк выросли на 1
(две строки обвязки против одного rustfmt-переноса в импорте), у страниц после блока уменьшились на
252, у `index.html` диапазон модуля сменился с 2 832 на 2 580 строк; после нормализации одних только
этих ссылок совпадают все 296. Новых страниц элементов нет: перенесённые имена приватны. Страниц
исходников 511 на базе и 512 на ветке: изменилась только `src/openscq30_lib/client/catalog.rs.html`,
добавилась `src/openscq30_lib/client/catalog/alarms.rs.html` (30 643 байта), остальные 510 совпадают
побайтово, а служебный `src-files.js` пополнился новой страницей. Rustdoc на обеих ревизиях без
предупреждений.

`docs/model-parity-1.2.json` не менялся: ссылок на `catalog.rs` в матрице нет, `--check` остаётся
зелёным (3 403/3 403: 3 231 `verified`, 172 `exception`).

Гейт на ветке (все шаги зелёные, логи в `D:\OpenSCL4-target\phase2-catalog-alarms-split\gate`):

- `cargo fmt --all --check` — exit 0;
- `cargo test --locked -p openscl4-models -p openscl4-session` — **1 391 passed, 0 failed**, ровно
  столько же, сколько на базе (1 391 в §22);
- `cargo test --locked -p openscq30-lib -p openscq30-desktop` — **891 passed, 0 failed, 2 ignored**
  (doctests), столько же, сколько на базе (891 + 2 в §22);
- `cargo clippy --locked -p openscl4-models --all-targets -- -D warnings`,
  `cargo clippy --locked -p openscl4-session --all-targets -- -D warnings` и
  `cargo clippy --locked -p openscq30-lib -p openscq30-desktop -p openscq30-android --all-targets
-- -D warnings` — 0 предупреждений;
- `cargo build --locked -p openscq30-desktop --bin openscl4` — exit 0;
- `python -m unittest discover -s scripts/tests -v` — **113 тестов**, exit 0;
- `python scripts/model_parity_surfaces.py --check` — **green**, exit 0;
- `prettier --check --end-of-line auto docs/dedup-baseline.md` — OK.

Порог плана в 1 500 product-строк `catalog.rs` по-прежнему превышает: после среза — 2 473
product-строки (2 580 физических). Выше порога остаются семь product-файлов: `session/src/command.rs`
(2 871), `desktop/src/pilot/app_wiring.rs` (2 701), `session/src/machine_impl.rs` (2 690),
`catalog.rs` (2 473), `models/src/driver.rs` (2 219), `models/src/device_state.rs` (2 093) и
`desktop/src/pilot/app_settings.rs` (2 079). Следующий кандидат — продолжение `catalog.rs`: кнопочные
хелперы от `enum ButtonLayout` до `fn call_button_command` (строки 1388–1668, 281 строка) в
отдельный модуль; следом — double-press, световые и звуковые помощники. Второй кандидат §Ф2 —
`session/src/command.rs` (2 871).

## 24. Ф2: пятый структурный split `lib/src/client/catalog.rs` → `catalog/buttons.rs`

Пятый PR фазы Ф2 плана дедупликации («разрезать god-файлы», `Refs #312`), продолжение
структурных split §6–§23: чистый структурный раскол `lib/src/client/catalog.rs` без изменения
поведения, публичного API и данных. Ветка `codex/phase2-catalog-buttons-split`, worktree
`D:\OpenSCL4-wt\phase2-catalog-buttons-split`, база `c626d638b` (`origin/master` после §23, PR #395),
`CARGO_TARGET_DIR=D:\OpenSCL4-target\phase2-catalog-buttons-split\check`.

§23 назвала следующим кандидатом кнопочные хелперы от `enum ButtonLayout` до `fn
call_button_command` (строки 1388–1668, 281 строка). Это третий срез `catalog.rs` (первый — §22,
второй — §23): взят связный блок строк 1386–1668 (283 строки) — doc-комментарий и `enum
ButtonLayout` с `button_layout`, а также `button_and_gesture`, `family_button`, `dual_button`,
`call_button_and_gesture`, `call_action_name`/`call_action_id`, `action_name`/`action_id`,
`button_setting`, `button_command`, `call_button_setting` и `call_button_command`. В диапазон §23 не
попали две строки над `enum` — его doc-комментарий (1386) и `#[derive]` (1387); перенос без них
оставил бы их висеть в родителе, поэтому блок начинается с них. Перед блоком — `fn local_command`
(…1384) и пустой разделитель (1385); после — пустой разделитель (1669) и `double_press_setting` с doc-комментарием
(1670–1671), которые в PR не входят. Легаси-таблицы `ACTION_NAMES` и `CALL_ACTION_NAMES` остаются в
`catalog.rs`: они объявлены выше блока и в именованный срез не входят; модуль импортирует их вместе
с общими `optional_select` и `CommandTranslationError`.

Блок дословно перенесён в новый приватный подмодуль
[`lib/src/client/catalog/buttons.rs`](../lib/src/client/catalog/buttons.rs): `catalog.rs` остаётся
файлом и получает `mod buttons;`. Прежние вызовы сохранены: `setting()` и `command()` в родителе
вызывают четыре помощника, поэтому родитель получает приватный `use buttons::{button_command,
button_setting, call_button_command, call_button_setting};`, а сами функции — `pub(super) fn`;
остальные перенесённые имена приватны и видны только внутри модуля. Шапка модуля — doc-комментарий,
три строки импортов (`openscl4_models`, `openscl4_session`, `openscq30_lib::settings`), строка
`super::{…}` и три пустые строки, всего восемь строк. Из импорта `openscl4_models` в `catalog.rs`
ушли четыре имени — `Button`, `DualButton`, `FamilyButton` и `Gesture`; rustfmt переразложил
оставшийся список на те же 11 строк, что и на базе.

Строк видимости четыре, и все — расширение видимости внутри приватного подмодуля: четыре помощника
стали `pub(super) fn`, потому что приватные имена подмодуля родителю не видны. Rustfmt сигнатуры не
переносил. Модуль приватный, поэтому эффективная видимость не выходит за `client::catalog`: новых
публичных имён нет, rustdoc их не показывает.

| Метрика                                                |                 До |              После |
| ------------------------------------------------------ | -----------------: | -----------------: |
| `lib/src/client/catalog.rs`, product-строки            |              2 473 |              2 191 |
| `lib/src/client/catalog.rs`, физические строки         |              2 580 |              2 298 |
| `lib/src/client/catalog/buttons.rs`, product-строки    |                  — |                291 |
| `lib/src/client/catalog/buttons.rs`, физические строки |                  — |                291 |
| `lib`, product-строки                                  |             50 163 |             50 172 |
| `lib`, product-файлов / исходных файлов                |          519 / 523 |          520 / 524 |
| Всего, product-строки                                  |            105 433 |            105 442 |
| Максимальный product-файл `lib`                        | `catalog.rs` 2 473 | `catalog.rs` 2 191 |

Числа — `python scripts/dedup_metrics.py`. `catalog.rs` уменьшился на 282 product-строки: 284
удалённых (283 строки блока и пустой разделитель) и две добавленные строки обвязки (`mod buttons;`
и приватный `use`); переразложение импорта оставило те же 11 строк, поэтому счётчик не сдвинуло.
`catalog/buttons.rs` — 291 product-строка: 283 перенесённые и восемь строк шапки. `lib` вырос на
девять строк = 291 в новом модуле − 282 в `catalog.rs`, а не на новый код.

Неизменность доказана поимённо: 279 из 283 строк блока побайтово равны телу нового модуля;
отличаются четыре строки сигнатур — все получили только префикс `pub(super) `, переносов rustfmt не
добавил. Других отличий нет. Скрипт сравнения восстанавливает базовый `catalog.rs` побайтово:
убрать `mod buttons;` и приватный `use buttons::…`, вернуть импорт `openscl4_models` к базовому
виду, вставить блок с пустым разделителем — все 2 580 строк совпадают с базой. `git diff
--color-moved=zebra` распознаёт 279 перемещённых строк с каждой стороны; из 291 удалённой строки
`catalog.rs` непарны 12 — семь строк импорта, четыре сигнатуры и пустой разделитель; из 300
добавленных непарны 21 — семь строк того же импорта, `mod buttons;`, приватный `use`, восемь строк
шапки и четыре сигнатуры.

Публичная поверхность сверена по rustdoc, собранному на базе и на ветке: 272 страницы элементов на
обеих ревизиях (296 файлов документации crate, включая 24 `sidebar-items.js`), `all.html` совпадает
побайтово; 285 из 296 общих файлов совпадают побайтово, 11 отличаются только `Source`-ссылками — у
страниц с кодом до точки вставки номера строк выросли на 2 (две строки обвязки), у страниц после
блока уменьшились на 282, у `index.html` диапазон модуля сменился с 2 580 на 2 298 строк; после
нормализации одних только этих ссылок совпадают все 296. Новых страниц элементов нет: перенесённые
имена приватны. Страниц исходников 512 на базе и 513 на ветке: изменилась только
`src/openscq30_lib/client/catalog.rs.html`, добавилась
`src/openscq30_lib/client/catalog/buttons.rs.html` (33 624 байта), остальные 511 совпадают
побайтово, а служебный `src-files.js` пополнился новой страницей. Rustdoc на обеих ревизиях без
предупреждений.

`docs/model-parity-1.2.json` не менялся: ссылок на `catalog.rs` в матрице нет, `--check` остаётся
зелёным (3 403/3 403: 3 231 `verified`, 172 `exception`).

Гейт на ветке (все шаги зелёные, логи в `D:\OpenSCL4-target\phase2-catalog-buttons-split\gate`):

- `cargo fmt --all --check` — exit 0;
- `cargo test --locked -p openscl4-models -p openscl4-session` — **1 391 passed, 0 failed**, ровно
  столько же, сколько на базе (1 391 в §23);
- `cargo test --locked -p openscq30-lib -p openscq30-desktop` — **891 passed, 0 failed, 2 ignored**
  (doctests), столько же, сколько на базе (891 + 2 в §23);
- `cargo clippy --locked -p openscl4-models --all-targets -- -D warnings`,
  `cargo clippy --locked -p openscl4-session --all-targets -- -D warnings` и
  `cargo clippy --locked -p openscq30-lib -p openscq30-desktop -p openscq30-android --all-targets
-- -D warnings` — 0 предупреждений;
- `cargo build --locked -p openscq30-desktop --bin openscl4` — exit 0;
- `python -m unittest discover -s scripts/tests -v` — **113 тестов**, exit 0;
- `python scripts/model_parity_surfaces.py --check` — **green**, exit 0;
- `prettier --check --end-of-line auto docs/dedup-baseline.md` — OK.

Порог плана в 1 500 product-строк `catalog.rs` по-прежнему превышает: после среза — 2 191
product-строка (2 298 физических). Выше порога остаются семь product-файлов: `session/src/command.rs`
(2 871), `desktop/src/pilot/app_wiring.rs` (2 701), `session/src/machine_impl.rs` (2 690),
`models/src/driver.rs` (2 219), `catalog.rs` (2 191), `models/src/device_state.rs` (2 093) и
`desktop/src/pilot/app_settings.rs` (2 079). Следующий кандидат — продолжение `catalog.rs`:
double-press и световые/цветовые помощники от `fn double_press_setting` до `fn color_hue` (строки
1388–1504, 117 строк); двойное нажатие логично дослать в `catalog/buttons.rs`, свет — в новый
`catalog/lights.rs`. Следом — звуковые помощники (`fn sound_mode_options`…`fn parse_sound_mode`) и
остальные setting-помощники. Второй кандидат §Ф2 — `session/src/command.rs` (2 871).

## 25. Ф2: шестой структурный split `lib/src/client/catalog.rs` → `catalog/helpers.rs`

Шестой PR фазы Ф2 плана дедупликации («разрезать god-файлы», `Refs #312`), продолжение
структурных split §6–§24: чистый структурный раскол `lib/src/client/catalog.rs` без изменения
поведения, публичного API и данных. Ветка `codex/phase2-catalog-helpers-split`, worktree
`D:\OpenSCL4-wt\phase2-catalog-helpers-split`, база `a77921ca9` (`origin/master` после §24, PR #396),
`CARGO_TARGET_DIR=D:\OpenSCL4-target\phase2-catalog-helpers-split\check`.

§24 назвала следующим кандидатом double-press и световые/цветовые помощники (строки 1388–1504,
117 строк), а следом — звуковые и остальные setting-помощники. Это четвёртый и финальный срез
`catalog.rs` (первый — §22, второй — §23, третий — §24): взят весь оставшийся связный блок
helper-функций строк 1357–2190 (834 строки) — от doc-комментария и `fn local_command` до
`parse_easy_chat_wait_time` включительно. В блок вошли `local_command`; double-press-помощники
`double_press_setting`/`double_press_command`; световые `lights_setting`/`lights_command`,
`parse_lights_mode`, `hue_to_color`/`color_hue`; конструкторы опций `optional_select`,
`optional_select_with_labels`, `information`, `information_with_translation`, `charging_text`,
`sleep_audio_code`, `toggle`, `i32_range`, `select`, `select_with_labels`, `displayed_option`;
звуковые `sound_mode_options`, `ambient_sound_mode_command`, `a3959_multi_scene_code`,
`ambient_cycle`; `case_features`/`case_feature_command`, `spatial_audio`, `limit_high_volume`,
`wind_noise_suppression`/`wind_noise_detected`,
`manual_noise_canceling_setting`/`manual_transparency_setting`, `adaptive_noise_canceling_code`,
`extended_noise_canceling_modes`, таблицы managed-режимов и `managed_noise_canceling_modes`,
`managed_option_value`, `managed_transparency_modes`, `is_dual_battery`, `voice_prompt`,
`low_battery_prompt`, `buttons_enabled`, `volume_balance`, `easy_chat_wait_time_code`,
`auto_power_off_table`/`auto_power_off_setting`/`auto_power_off_command` и все `parse_*`-помощники.
Перед блоком — `impl std::error::Error for CommandTranslationError` (1355) и пустой разделитель
(1356); после — пустой разделитель (2191) и `#[cfg(test)]` (2192), которые в PR не входят.
`categories`/`setting`/`command`, `Command`, `LocalWrite`, `CommandTranslationError`, таблицы и
константы строк 76–172 (`ACTION_NAMES`, `CALL_ACTION_NAMES`, `LIGHTS_MODES`,
`A3116_AUTO_POWER_OFF_*` и остальные) и тесты остаются в `catalog.rs`; модуль импортирует нужные
таблицы и три общих элемента (`CommandTranslationError`, `LocalWrite`, `RememberedStrengths`).

Блок дословно перенесён в новый приватный подмодуль
[`lib/src/client/catalog/helpers.rs`](../lib/src/client/catalog/helpers.rs): `catalog.rs` остаётся
файлом и получает `mod helpers;`. Прежние публичные пути сохранены реэкспортом `pub use
helpers::{displayed_option, sleep_audio_code};` — это единственные публичные имена блока: других
`pub` в перенесённом коде не было. Пятьдесят три приватных элемента стали `pub(super)` и
импортированы в родителя приватным `use helpers::{…};`: 52 из них (50 функций и две константы
`NAMED_MANUAL_LEVELS`, `D1202_ADAPTIVE_LEVELS`) вызывают `setting()` и `command()`; пятьдесят
третья — `optional_select`: её вызывает `buttons.rs` через `super::optional_select`, поэтому
родитель реимпортирует её приватно, а `catalog/buttons.rs` не меняется. `optional_select` —
единственное имя в `use helpers`, которое сам `catalog.rs` не вызывает.

Шапка модуля — одна строка doc-комментария и 27 строк импортов и пустых строк, всего 28 строк:
`std::borrow::Cow`, десять строк `openscl4_models` (32 имени), `openscl4_session::SessionCommand`,
строка `openscq30_lib::settings` (6 имён), `palette::{Hsv, IntoColor, Srgb, rgb::Rgb}`,
`crate::i18n::fl` и семь строк `super::{…}` (14 констант и `CommandTranslationError`, `LocalWrite`,
`RememberedStrengths`). Из импорта `openscl4_models` в `catalog.rs` ушли 22 имени; десять общих
(`DeviceState`, `ExtendedSoundModeSetting`, `ManagedSoundModeField`, `ModelDriver`,
`NoiseCancelingMode`, `PostSleepAudio`, `SoundMode`, `SoundModeSetting`, `TransparencyMode`,
`TransportationMode`) остались в обоих модулях. Из `openscq30_lib::settings` в `catalog.rs` ушли
`ModifiableSelectCommand` и `Range`, из `catalog.rs` целиком ушёл импорт `palette`; `use
openscl4_session` в родителе по-прежнему импортирует оба имени (`QuickPresetValues` и
`SessionCommand`).

Строк видимости 53: 51 функция и две константы получили `pub(super)` — расширение видимости внутри
приватного подмодуля, потому что приватные имена ребёнка родителю не видны. Rustfmt переразложил
девять сигнатур (`select_with_labels`, `extended_noise_canceling_modes`, `managed_option_value`,
`parse_a3959_multi_scene`, `parse_transparency_mode`, `parse_transportation_mode`,
`parse_spatial_audio_mode`, `parse_refresh_rate`, `parse_easy_chat_wait_time`) на 30 строк вместо
девяти (+21 строка); остальные 44 строки определений отличаются только префиксом `pub(super) `.
Модуль приватный, поэтому эффективная видимость не выходит за `client::catalog`: новых публичных
имён нет, rustdoc показывает только прежние `displayed_option` и `sleep_audio_code` на их прежних
путях.

| Метрика                                                |                 До |              После |
| ------------------------------------------------------ | -----------------: | -----------------: |
| `lib/src/client/catalog.rs`, product-строки            |              2 191 |              1 367 |
| `lib/src/client/catalog.rs`, физические строки         |              2 298 |              1 474 |
| `lib/src/client/catalog/helpers.rs`, product-строки    |                  — |                883 |
| `lib/src/client/catalog/helpers.rs`, физические строки |                  — |                883 |
| `lib`, product-строки                                  |             50 172 |             50 231 |
| `lib`, product-файлов / исходных файлов                |          520 / 524 |          521 / 525 |
| Всего, product-строки                                  |            105 442 |            105 501 |
| Максимальный product-файл `lib`                        | `catalog.rs` 2 191 | `catalog.rs` 1 367 |

Числа — `python scripts/dedup_metrics.py`. `catalog.rs` уменьшился на 824 product-строки: 848
удалённых (834 строки блока, пустой разделитель и 13 строк импорта) и 24 добавленных (5 строк
импорта, `mod helpers;`, 17-строчный приватный `use helpers::{…}` и однострочный `pub use
helpers::{…}`). `catalog/helpers.rs` — 883 product-строки: 855 строк тела (834 перенесённые плюс
21 строка переносов rustfmt) и 28 строк шапки. `lib` вырос на 59 строк = 883 в новом модуле − 824
в `catalog.rs`, а не на новый код.

Порог плана в 1 500 product-строк `catalog.rs` наконец ниже: 1 367 product-строк (1 474
физических). Это по-прежнему самый большой product-файл `lib`, но в `lib` больше нет product-файлов
выше порога: `helpers.rs` (883) занимает третье место после `catalog.rs` и
`devices/soundcore/common/device.rs` (909). Выше порога остаются шесть product-файлов:
`session/src/command.rs` (2 871), `desktop/src/pilot/app_wiring.rs` (2 701),
`session/src/machine_impl.rs` (2 690), `models/src/driver.rs` (2 219),
`models/src/device_state.rs` (2 093) и `desktop/src/pilot/app_settings.rs` (2 079). Файл
`catalog.rs` закрыт: дальнейшее его деление — уже не необходимость порога, а отдельный шаг;
следующий кандидат §Ф2 — `session/src/command.rs` (2 871).

Неизменность доказана поимённо: 781 из 834 строк блока побайтово равны телу нового модуля;
отличаются 53 строки определений — 44 получили только префикс `pub(super) `, а девять rustfmt
переразложил на 30 строк (+21). Других отличий нет. Скрипт сравнения восстанавливает базовый
`catalog.rs`: убрать `mod helpers;`, приватный `use helpers::{…}` и `pub use helpers::{…}`, вернуть
базовые импорты, вставить тело `helpers.rs` без `pub(super) ` с разделителем и прогнать rustfmt —
все 2 298 строк совпадают с базой побайтово. `git diff --color-moved=zebra` распознаёт 776
перемещённых строк на стороне удаления (775 строк блока и строку импорта `palette`) и 778 на
стороне добавления (те же 776 плюс две дублирующиеся строки параметров `select_with_labels`); из
848 удалённых строк `catalog.rs` непарны 72 (12 строк импорта, 53 изменённые строки определений,
шесть строк тел `toggle`/`spatial_audio`, которые git спарил с другими копиями, и пустой
разделитель), из 907 добавленных строк непарны 129 (24 строки обвязки `catalog.rs` и 105 строк
нового модуля: 27 строк шапки без перемещённой строки `palette`, 53 строки определений, 19 строк
переносов rustfmt и те же шесть строк тел).

Публичная поверхность сверена по rustdoc, собранному на базе и на ветке: 296 файлов документации
crate на базе и 298 на ветке (272 HTML-страницы элементов на обеих ревизиях, две добавленные
страницы — 532-байтовые редиректы `client/catalog/helpers/fn.*.html` на прежние публичные страницы,
такой же служебный артефакт, как в §22, и 24 `sidebar-items.js`). `all.html` совпадает побайтово;
285 из 296 общих файлов совпадают побайтово, 11 отличаются только `Source`-ссылками — у страниц с
кодом до точки вставки номера строк выросли на 11, у `client/catalog/index.html` диапазон модуля
сменился с 2 298 на 1 474 строки, а у страниц `fn.displayed_option.html` и
`fn.sleep_audio_code.html` источник переехал с `catalog.rs` на `helpers.rs`; после нормализации
одних только этих ссылок совпадают все 296. Новых публичных имён и сигнатур нет; rustdoc на обеих
ревизиях без предупреждений. Страниц исходников 513 на базе и 514 на ветке: изменилась только
`src/openscq30_lib/client/catalog.rs.html`, добавилась
`src/openscq30_lib/client/catalog/helpers.rs.html` (96 691 байт), остальные 512 совпадают
побайтово.

`docs/model-parity-1.2.json` не менялся: ссылок на `catalog.rs` в матрице нет, `--check` остаётся
зелёным (3 403/3 403: 3 231 `verified`, 172 `exception`).

Гейт на ветке (все шаги зелёные, логи в `D:\OpenSCL4-target\phase2-catalog-helpers-split\gate`):

- `cargo fmt --all --check` — exit 0;
- `cargo test --locked -p openscl4-models -p openscl4-session` — **1 391 passed, 0 failed**, ровно
  столько же, сколько на базе (1 391 в §24);
- `cargo test --locked -p openscq30-lib -p openscq30-desktop` — **891 passed, 0 failed, 2 ignored**
  (doctests), столько же, сколько на базе (891 + 2 в §24);
- `cargo clippy --locked -p openscl4-models --all-targets -- -D warnings`,
  `cargo clippy --locked -p openscl4-session --all-targets -- -D warnings` и
  `cargo clippy --locked -p openscq30-lib -p openscq30-desktop -p openscq30-android --all-targets
-- -D warnings` — 0 предупреждений;
- `cargo build --locked -p openscq30-desktop --bin openscl4` — exit 0; дополнительно
  `cargo check --locked -p openscq30-cli --all-targets` — exit 0 (CLI-потребитель каталога не входит
  в обязательный гейт §24);
- `python -m unittest discover -s scripts/tests -v` — **113 тестов**, exit 0;
- `python scripts/model_parity_surfaces.py --check` — **green**, exit 0;
- `prettier --check --end-of-line auto docs/dedup-baseline.md` — OK.

## 26. Ф2: седьмой структурный split `session/src/command.rs` → `command_types.rs`

Седьмой PR фазы Ф2 плана дедупликации («разрезать god-файлы», `Refs #312`), продолжение
структурных split §6–§25: чистый структурный раскол `core/crates/session/src/command.rs` без
изменения поведения, публичного API и данных. Ветка `codex/phase2-command-split`, worktree
`D:\OpenSCL4-wt\phase2-command-split`, база `45a5ea48a` (`origin/master` после §25, PR #397),
`CARGO_TARGET_DIR=D:\OpenSCL4-target\phase2-command-split`.

§25 назвала следующим кандидатом `session/src/command.rs` (2 871 product-строка, 2 871
физическая). Первым срезом взят связный верхний блок типов строк 31–446 (416 строк): `CommandId`,
`QuickPresetValues` с inline-`impl` (`first_field`, `mode_unsupported`), `AlarmChange` с
inline-`impl` (`command`, `write_body`) и `SessionCommand`. Перед блоком — 29 строк импортов и
пустой разделитель (30); после — пустой разделитель (447) и `impl SessionCommand` (448–1025, 578
строк), которые в PR не входят. `impl SessionCommand`, `WriteStep`/`WriteTarget`, разрешённые
записи, типы результата и ошибки остаются в `command.rs` дословно. В `command.rs` нет
`#[cfg(test)]`-кода, поэтому product- и физические строки совпадают на обеих ревизиях.

Блок дословно перенесён в новый приватный модуль
[`core/crates/session/src/command_types.rs`](../core/crates/session/src/command_types.rs). Корень
crate получил одну строку — объявление `mod command_types;` рядом с `mod command;`. В `command.rs`
добавлен реэкспорт `pub use crate::command_types::{AlarmChange, CommandId, QuickPresetValues,
SessionCommand};` — `command` остаётся модулем-фасадом со своими прежними публичными путями
(`crate::command::…`), а `lib.rs` по-прежнему реэкспортирует те же девять имён через `command`,
поэтому `crate::SessionCommand` и остальные публичные пути не менялись. Шапка нового
модуля — 18 строк: doc-комментарий, `ProbeId` из `openscl4_diagnostics`, импорт `openscl4_models`
(32 записи: 30 типов, модуль `d1301` и `Alarm`), три crate-имени (`SoundMode`, `SoundModeSetting`,
`WriteTarget`) и `#[cfg(doc)]`-импорт трёх имён.

Строка видимости одна: приватный помощник `QuickPresetValues::mode_unsupported` стал
`pub(crate) fn`, потому что его вызывает оставшийся в `command.rs` `impl SessionCommand::validate`,
а приватное имя соседнего модуля родителю не видно. Модуль приватный, поэтому эффективная
видимость не выходит за crate: новых публичных имён нет, rustdoc метод не показывает. Ещё две
строки шапки — `#[cfg(doc)]` и импорт `CommandError`, `CommandOutcome`, `DispatchError`: эти три
имени встречаются только во внутридоковых ссылках перенесённых doc-комментариев (семь ссылок).
Обычный импорт дал бы `unused_imports`, потому что rustc не считает doc-ссылки использованием, а
без импорта rustdoc не разрешает ссылки; `#[cfg(doc)]` оставляет импорт видимым только rustdoc.
Сам текст doc-комментариев не менялся.

Шапка `command.rs` переписана: ушли 24 строки старого импорта — десять модельных имён
(`A3959MultiScene`, `A3959NoiseCancelingMode`, `Capabilities`, `ListeningMode`,
`MultiSceneNoiseCanceling`, `NoiseCancelingMode`, `PeerId`, `PostSleepAudio`, `TransportationMode`)
и модуль `d1301` из `openscl4_models`, а также `ProbeId` из `openscl4_diagnostics`. `Alarm` и
`D1301Setting` остались (`CommandOutcome::Alarms`, D1301-помощники), поэтому строка `d1301`
сменилась с `d1301::{self, Alarm, D1301Setting}` на `d1301::{Alarm, D1301Setting}`; `ProbeResult`
тоже остался. Из 29 строк старого импорта пять совпали с новыми побайтово, а 24 заменены;
новых строк шапки — 23: импорт диагностики, сжатый на строку список моделей, реэкспорт и
crate-импорт. Число строк шапки не изменилось — 30, сжатый список моделей освободил строку
под реэкспорт.

| Метрика                                           |                 До |                   После |
| ------------------------------------------------- | -----------------: | ----------------------: |
| `session/src/command.rs`, product-строки          |              2 871 |                   2 454 |
| `session/src/command.rs`, физические строки       |              2 871 |                   2 454 |
| `session/src/command_types.rs`, product-строки    |                  — |                     434 |
| `session/src/command_types.rs`, физические строки |                  — |                     434 |
| `core/crates`, product-строки                     |             31 687 |                  31 705 |
| `core/crates`, product-файлов / исходных файлов   |           64 / 130 |                65 / 131 |
| Всего, product-строки                             |            105 501 |                 105 519 |
| Максимальный product-файл `core/crates`           | `command.rs` 2 871 | `machine_impl.rs` 2 690 |

Числа — `python scripts/dedup_metrics.py`. `command.rs` уменьшился на 417 product-строк: 416 строк
блока и пустой разделитель (447) ушли, а шапка осталась 30 строк. `command_types.rs` — 434
product-строки: 416 строк тела (415 перенесённых побайтово и одна изменённая строка видимости) и 18
строк шапки. `core/crates` вырос на 18 строк = 434 в новом модуле − 417 в `command.rs` + строка
объявления в `lib.rs`, а не на новый код. В `lib`, `desktop/src/pilot` и `desktop/ui` числа не
менялись.

Неизменность доказана поимённо: 415 из 416 строк блока побайтово равны телу нового модуля;
отличается одна строка — `fn mode_unsupported` → `pub(crate) fn mode_unsupported` (видимость).
Других отличий нет. Хвост `command.rs` от `impl SessionCommand` до конца файла (2 424 строки)
побайтово равен базе. Скрипт сравнения восстанавливает базовые файлы побайтово: убрать `mod
command_types;` из `lib.rs` (все 102 строки совпадают), вернуть в `command.rs` базовую шапку
импортов, вставить тело модуля без `pub(crate) `, пустой разделитель и хвост — все 2 871 строка
совпадают с базой. `git diff --color-moved=zebra` распознаёт 415 перемещённых строк с каждой
стороны. Из 440 удалённых строк `command.rs` непарны 25 — 24 строки старого импорта и изменённая
строка сигнатуры; из 458 добавленных непарны 43 — 23 строки шапки `command.rs`, 18 строк шапки
нового модуля, изменённая строка сигнатуры и строка `mod` в `lib.rs`.

Публичная поверхность сверена по rustdoc, собранному на базе и на ветке: 116 файлов документации
crate на обеих ревизиях, `all.html` совпадает побайтово; 99 из 112 общих файлов совпадают
побайтово, 13 отличаются только `Source`-ссылками — у страниц перенесённых имён источник переехал
с `command.rs` на `command_types.rs`, у остальных страниц `command.rs` номера строк сдвинулись на
−417, а у страниц `lib.rs` — на +1 из-за объявления `mod command_types;`. Четыре
страницы-редиректа публичных имён приватного модуля переехали из `command/` в `command_types/`
вместе с именами (448–480 байт, содержимое побайтово одинаково, цель — прежняя публичная
страница); пять редиректов типов, не входивших в срез, остались в `command/`. Новых публичных имён
и сигнатур нет; rustdoc на обеих ревизиях без предупреждений (`cargo doc` на ветке с `-D warnings`).
Страниц исходников 7 на базе и 8 на ветке: изменились `command.rs.html` (2 872 → 2 455 строк) и
`lib.rs.html` (+1 строка), добавилась `command_types.rs.html` (47 055 байт); остальные пять совпадают
побайтово, а служебный `src-files.js` пополнился новой страницей.

`docs/model-parity-1.2.json` не менялся: ссылок на `command.rs` в матрице нет, `--check` остаётся
зелёным (3 403/3 403: 3 231 `verified`, 172 `exception`).

Гейт на ветке (все шаги зелёные, логи в `D:\OpenSCL4-target\phase2-command-split\gate`):

- `cargo fmt --all --check` — exit 0;
- `cargo test --locked -p openscl4-models -p openscl4-session` — **1 391 passed, 0 failed**, ровно
  столько же, сколько на базе (1 391 в §25);
- `cargo test --locked -p openscq30-lib -p openscq30-desktop` — **891 passed, 0 failed, 2 ignored**
  (doctests), столько же, сколько на базе (891 + 2 в §25);
- `cargo clippy --locked -p openscl4-models --all-targets -- -D warnings`,
  `cargo clippy --locked -p openscl4-session --all-targets -- -D warnings` и
  `cargo clippy --locked -p openscq30-lib -p openscq30-desktop -p openscq30-android --all-targets
-- -D warnings` — 0 предупреждений;
- `cargo build --locked -p openscq30-desktop --bin openscl4` — exit 0;
- `python -m unittest discover -s scripts/tests -v` — **113 тестов**, exit 0;
- `python scripts/model_parity_surfaces.py --check` — **green**, exit 0;
- `cargo doc --locked -p openscl4-session --no-deps` с `RUSTDOCFLAGS=-D warnings` — exit 0;
- `prettier --check --end-of-line auto docs/dedup-baseline.md` — OK.

Порог плана в 1 500 product-строк `command.rs` по-прежнему превышает: после среза — 2 454
product-строки (2 454 физических). Выше порога остаются шесть product-файлов:
`desktop/src/pilot/app_wiring.rs` (2 701), `session/src/machine_impl.rs` (2 690),
`session/src/command.rs` (2 454), `models/src/driver.rs` (2 219), `models/src/device_state.rs`
(2 093) и `desktop/src/pilot/app_settings.rs` (2 079). Максимальный product-файл `core/crates`
теперь `machine_impl.rs` (2 690), общий максимум — `app_wiring.rs` (2 701). Следующий кандидат по
§Ф2 — `impl SessionCommand` (на этой ветке строки 31–608, 578 строк) в отдельный модуль; после
него `command.rs` — шапка, `WriteStep`/`WriteTarget` и разрешённые записи, типы результата и
ошибки: около 1 876 product-строк, всё ещё выше порога, поэтому второй срез `command.rs` остаётся
следующим шагом.

## 27. Ф2: восьмой структурный split `session/src/command.rs` → `command_impl.rs`

Восьмой PR фазы Ф2 плана дедупликации («разрезать god-файлы», `Refs #312`), продолжение
структурных split §6–§26: чистый структурный раскол `core/crates/session/src/command.rs` без
изменения поведения, публичного API и данных. Ветка `codex/phase2-command-impl-split`, worktree
`D:\OpenSCL4-wt\phase2-command-impl-split`, база `a8d63388a` (`origin/master` после §26, PR #398),
`CARGO_TARGET_DIR=D:\OpenSCL4-target\phase2-command-impl-split`.

§26 назвала следующим кандидатом `impl SessionCommand` (строки 31–608, 578 строк). Он и перенесён —
от `impl SessionCommand {` до закрывающей `}`; ни одна строка не разрезана. В `command.rs` остались
шапка, `WriteStep`/`WriteTarget` и разрешённые записи, типы результата и ошибки; `SessionCommand` и
остальные типы по-прежнему определены в `command_types.rs`.

Блок дословно перенесён в новый приватный модуль
[`core/crates/session/src/command_impl.rs`](../core/crates/session/src/command_impl.rs). Корень
crate получил одну строку — объявление `mod command_impl;` между `mod command;` и
`mod command_types;`. Шапка модуля — 12 строк: doc-комментарий, импорт девяти имён из
`openscl4_models` (`A3959SoundModeSetting`, `AUTO_POWER_OFF_DURATION_COUNT`,
`AmbientSoundModeCycleState`, `AutoPowerOffSetting`, `DeviceState`, `EqualizerSetting`,
`ExtendedSoundModeSetting`, `ModelError`, `SoundMode`), `#[cfg(doc)]`-импорт `CommandError` и
crate-импорт `DispatchError`, `SessionCommand`. Всего в модуле 590 product-строк: 578 перенесённых
и 12 строк шапки.

Строк видимости — ноль: все шесть методов (`validate`, `unavailable`,
`replaces_pending_equalizer`, `a3959_submode`, `check_state`, `requested_equalizer`) уже были
`pub(crate)`, а перенесённый `impl` не обращается к приватным именам `command.rs` — только к
`Self`-методам. `SessionCommand` — публичный enum в приватном `command_types`, реэкспортированный
из `command.rs`; `pub use crate::command_types::{AlarmChange, CommandId, QuickPresetValues,
SessionCommand};` не менялся, поэтому пути `crate::command::SessionCommand` и `crate::SessionCommand`
прежние. `#[cfg(doc)]`-импорт нужен одной внутридоковой ссылке [`CommandError::Unavailable`] в
`unavailable` (как в §26): rustc не считает doc-ссылки использованием, а без импорта rustdoc не
разрешает ссылку; текст комментария не менялся.

Шапка `command.rs` переписана: из импорта `openscl4_models` ушло одно имя —
`AUTO_POWER_OFF_DURATION_COUNT` (оно переехало в `command_impl.rs`); список из 80 имён в 25 строках
(2–26) стал списком из 79 имён в 24 строках (2–25). Из 30 строк старой шапки (включая пустой
разделитель) 11 совпали побайтово (пять верхних строк и шесть нижних — `WireRequest`, `d1301`,
`};`, реэкспорт, crate-импорт и разделитель), 19 строк заменены 18: сдвинулась только разбивка
списка на строки. Остальные импорты `command.rs` (`ProbeResult`, `Alarm`, `D1301Setting` и прочие
имена, нужные хвосту, а также `DeviceState`, `ModelDriver`, `SessionError`, `SoundMode`,
`SoundModeSetting`) остались на месте: `SoundMode` и прочие используются в `WriteTarget`/ожиданиях
и ошибках, поэтому их не пришлось переносить.

| Метрика                                          |                      До |                   После |
| ------------------------------------------------ | ----------------------: | ----------------------: |
| `session/src/command.rs`, product-строки         |                   2 454 |                   1 874 |
| `session/src/command.rs`, физические строки      |                   2 454 |                   1 874 |
| `session/src/command_impl.rs`, product-строки    |                       — |                     590 |
| `session/src/command_impl.rs`, физические строки |                       — |                     590 |
| `core/crates`, product-строки                    |                  31 705 |                  31 716 |
| `core/crates`, product-файлов / исходных файлов  |                65 / 131 |                66 / 132 |
| Всего, product-строки                            |                 105 519 |                 105 530 |
| Максимальный product-файл `core/crates`          | `machine_impl.rs` 2 690 | `machine_impl.rs` 2 690 |

Числа — `python scripts/dedup_metrics.py`. `command.rs` уменьшился на 580 product-строк: 578 —
перенесённый `impl`, 1 — пустой разделитель после него (строка 609) и 1 — укоротившаяся шапка.
`command_impl.rs` — 590 product-строк: 578 перенесённых и 12 строк шапки. `core/crates` вырос на
11 строк = 590 нового модуля − 580 у `command.rs` + строка объявления в `lib.rs`. В `lib`,
`desktop/src/pilot` и `desktop/ui` числа не менялись.

Неизменность доказана поимённо: все 578 строк `impl` (строки 13–590 нового модуля) побайтово равны
строкам 31–608 базы; хвост `command.rs` от doc-комментария `WriteStep` до конца файла (1 845 строк,
строки 30–1 874) побайтово равен базе (строки 610–2 454). `command_types.rs` не менялся (434 строки).
Скрипт сравнения восстанавливает базовые файлы побайтово: убрать `mod command_impl;` из `lib.rs`
(все 103 строки совпадают с базой), вернуть в `command.rs` базовую шапку и вставить `impl` с пустым
разделителем — все 2 454 строки совпадают с базой. `git diff --color-moved=zebra` распознаёт 578
перемещённых строк с каждой стороны. Из 598 удалённых строк `command.rs` непарны 20 — 19 строк
старого импорта и удалённый пустой разделитель; из 609 добавленных непарны 31 — 18 строк шапки
`command.rs`, 12 строк шапки нового модуля и строка `mod` в `lib.rs`.

Публичная поверхность сверена по rustdoc, собранному на базе и на ветке с `RUSTDOCFLAGS=-D warnings`:
в `openscl4_session` 116 файлов на обеих ревизиях, `all.html` совпадает побайтово, 107 из 116 общих
файлов совпадают побайтово. Девять страниц отличаются только `Source`-ссылками: у шести страниц имён из `command.rs`
(`CommandError`, `CommandOutcome`, `DispatchError`, `PresetFieldMismatch`, `SessionError`,
`CommandResult`) номера строк сдвинулись на −580, у четырёх страниц `lib.rs` (`IoStage`,
`SessionError`, `SessionEvent`, `index.html`) — на +1; `SessionError` входит в обе группы. Страница
`enum.SessionCommand.html` совпадает побайтово: все шесть методов `pub(crate)`, rustdoc их не
публикует. Девять страниц-редиректов (пять в `command/`, четыре в `command_types/`) совпадают
побайтово и ведут на прежние цели; новых публичных имён и сигнатур нет. Страниц исходников 8 на
базе и 9 на ветке: `command.rs.html` 279 282 → 210 050 байт, добавилась `command_impl.rs.html`
(70 582 байта), `lib.rs.html` 12 031 → 12 115 байт, остальные шесть совпадают побайтово;
`src-files.js` пополнился новой страницей, `crates.js` не менялся.

`docs/model-parity-1.2.json` не менялся: ссылок на `command.rs` в матрице нет, `--check` остаётся
зелёным (3 403/3 403: 3 231 `verified`, 172 `exception`).

Гейт на ветке (все шаги зелёные, логи в `D:\OpenSCL4-target\phase2-command-impl-split`):

- `cargo fmt --all --check` — exit 0;
- `cargo test --locked -p openscl4-models -p openscl4-session` — **1 391 passed, 0 failed**, ровно
  столько же, сколько на базе (1 391 в §26);
- `cargo test --locked -p openscq30-lib -p openscq30-desktop` — **891 passed, 0 failed, 2 ignored**
  (doctests), столько же, сколько на базе (891 + 2 в §26);
- `cargo clippy --locked -p openscl4-models --all-targets -- -D warnings`,
  `cargo clippy --locked -p openscl4-session --all-targets -- -D warnings` и
  `cargo clippy --locked -p openscq30-lib -p openscq30-desktop -p openscq30-android --all-targets
-- -D warnings` — 0 предупреждений;
- `cargo build --locked -p openscq30-desktop --bin openscl4` — exit 0;
- `python -m unittest discover -s scripts/tests -v` — **113 тестов**, exit 0;
- `python scripts/model_parity_surfaces.py --check` — **green**, exit 0;
- `cargo doc --locked -p openscl4-session --no-deps` с `RUSTDOCFLAGS=-D warnings` — exit 0 на обеих
  ревизиях;
- `prettier --check --end-of-line auto docs/dedup-baseline.md` — OK.

Порог плана в 1 500 product-строк `command.rs` по-прежнему превышает: после среза — 1 874
product-строки (1 874 физических). Выше порога остаются шесть product-файлов:
`desktop/src/pilot/app_wiring.rs` (2 701), `session/src/machine_impl.rs` (2 690),
`models/src/driver.rs` (2 219), `models/src/device_state.rs` (2 093),
`desktop/src/pilot/app_settings.rs` (2 079) и `session/src/command.rs` (1 874). Максимальный
product-файл `core/crates` — `machine_impl.rs` (2 690), общий максимум — `app_wiring.rs` (2 701).
Следующий кандидат по §Ф2 — второй срез `command.rs`: `impl WriteTarget` (на этой ветке строки
414–1214, 801 строка) в отдельный модуль вместе с нужными ему `WriteStep`/ожиданиями и помощниками
(`spatial_audio_expectation`, `spatial_audio_steps`, `button_configuration_matches`); для этого
понадобится поднять видимость `WriteStep::{frame, from_wire}` и трёх помощников. После такого среза
`command.rs` опустится примерно до 1 070 product-строк, ниже порога.

## 28. Ф2: девятый структурный split `session/src/command.rs` → `command_writes.rs`

Девятый PR фазы Ф2 плана дедупликации («разрезать god-файлы», `Refs #312`), продолжение
структурных split §6–§27: чистый структурный раскол `core/crates/session/src/command.rs` без
изменения поведения, публичного API и данных. Ветка `codex/phase2-command-writetarget-split`,
worktree `D:\OpenSCL4-wt\phase2-command-writetarget-split`, база `084308e96` (`origin/master` после
§27, PR #399), `CARGO_TARGET_DIR=D:\OpenSCL4-target\phase2-command-writetarget-split\check`.

§27 назвала следующим кандидатом второй срез `command.rs`: `impl WriteTarget` (строки 414–1209,
796 строк) вместе с нужными ему `WriteStep`/ожиданиями и помощниками. Перенесены: `WriteStep` с
inline-`impl` (строки 30–76, 47 строк), `spatial_audio_expectation` (78–86, 9), `spatial_audio_steps`
(88–125, 38), четыре expectation-типа `ExtendedSoundModeExpectation`,
`AmbientNoiseCancelingExpectation`, `AmbientTransparencyExpectation`, `A3959SubmodeExpectation`
(127–169, 43), `impl WriteTarget` (414–1209, 796) и `button_configuration_matches` (1211–1226, 16)
— всего 949 строк. В `command.rs` остались `ResolvedWrite`, `ExpectedValues`, `Confirmation`,
`WriteTarget` (строки 171–412), типы результата и ошибок (`CommandOutcome`, `DispatchError`,
`PresetFieldMismatch`, `CommandError`, `CommandResult`, `impl CommandError`), реэкспорт
`command_types` и шапка; ни одна строка не разрезана.

Блоки дословно перенесены в новый приватный модуль
[`core/crates/session/src/command_writes.rs`](../core/crates/session/src/command_writes.rs). Корень
crate получил одну строку — объявление `mod command_writes;` после `mod command_types;`. Шапка
модуля — 23 строки: doc-комментарий, импорт 48 имён из `openscl4_models` (17 строк, включая
`d1301::D1301Setting`), импорт `Confirmation`, `ExpectedValues`, `ResolvedWrite`, `WriteTarget` из
`crate::command` и `DeviceState`, `ModelDriver`, `SoundMode` из `crate`; итого 977 product-строк —
949 перенесённых, 23 строки шапки и пять пустых разделителей.

Строк видимости — ноль: перенесённые объявления, поля и методы сохранили прежнюю видимость;
`WriteStep::{frame, from_wire}` и три помощника остались приватными в новом модуле, потому что
вызываются только перенесёнными `spatial_audio_steps` и `impl WriteTarget`. Модуль `command_writes`
приватный, поэтому эффективная видимость не меняется. Пути `crate::command::…` сохранены:
`WriteStep` и четыре expectation-типа, которые `machine_types.rs` и `machine_impl.rs` импортируют
через `command`, реэкспортированы строкой `pub use crate::command_writes::{…}` (пять имён);
`ResolvedWrite`, `ExpectedValues`, `Confirmation` и `WriteTarget` остались определены в
`command.rs`, поэтому `crate::command::WriteTarget` и остальные пути не менялись. `lib.rs`
по-прежнему делает `pub(crate) use command::WriteTarget;`.

Шапка `command.rs` переписана: из 29 строк старой шапки 23 строки импорта удалены (четыре строки
списка моделей совпали с шапкой нового модуля), 14 строк добавлено — переразбитый список из 40
модельных имён (10 строк), реэкспорт `command_writes` (4 строки) и crate-импорт `DeviceState`,
`SessionError`, `SoundMode`, `SoundModeSetting`; шесть строк (`ProbeResult`, `use
openscl4_models::{`, `};`, пустой разделитель после импорта, реэкспорт `command_types` и пустой
разделитель перед первым типом) остались на месте. Всего в двух файлах 88 модельных имён: 79
прежних и девять общих, нужных обеим частям (`ModelError`, `SpatialAudioState`,
`ExtendedSoundModeSetting` и др.).

| Метрика                                            |                      До |                   После |
| -------------------------------------------------- | ----------------------: | ----------------------: |
| `session/src/command.rs`, product-строки           |                   1 874 |                     910 |
| `session/src/command.rs`, физические строки        |                   1 874 |                     910 |
| `session/src/command_writes.rs`, product-строки    |                       — |                     977 |
| `session/src/command_writes.rs`, физические строки |                       — |                     977 |
| `core/crates`, product-строки                      |                  31 716 |                  31 730 |
| `core/crates`, product-файлов / исходных файлов    |                66 / 132 |                67 / 133 |
| Всего, product-строки                              |                 105 530 |                 105 544 |
| Максимальный product-файл `core/crates`            | `machine_impl.rs` 2 690 | `machine_impl.rs` 2 690 |

Числа — `python scripts/dedup_metrics.py`. `command.rs` уменьшился на 964 product-строки: в файле
осталось 896 строк базы (шапка 29 → 20, блоки 171–412 и 1228–1874 без изменений, минус пустой
разделитель 1227) и добавлено 14 строк шапки. `command_writes.rs` — 977 product-строк: 949
перенесённых, 23 строки шапки и пять пустых разделителей. `core/crates` вырос на 14 строк = 977
нового модуля − 964 у `command.rs` + строка объявления в `lib.rs`. В `lib`, `desktop/src/pilot` и
`desktop/ui` числа не менялись.

Неизменность доказана поимённо: все 949 строк перенесённых блоков побайтово равны базе (строки
30–76, 78–86, 88–125, 127–169, 414–1209, 1211–1226); блоки, оставшиеся в `command.rs`, —
`ResolvedWrite`, `ExpectedValues`, `Confirmation`, `WriteTarget`, `CommandOutcome`…`CommandError`
и его `impl` (строки 171–412 и 1228–1874) — тоже побайтово равны базе. Скрипт сравнения
восстанавливает базовый `command.rs` побайтово: старая шапка (29 строк), строки 24–163 и 165–977
нового модуля, строки 20–263 и 264–910 `command.rs` и удалённый пустой разделитель 1227 — все
1 874 строки совпадают. `git diff --color-moved=zebra` распознаёт 958 перемещённых строк с каждой
стороны: 953 строки тела (949 строк кода и четыре пустых разделителя) и пять строк шапки (четыре
строки импорта и пустой разделитель). Из 978 удалённых строк `command.rs` непарны 20 — 19 строк
старой шапки и удалённый пустой разделитель; из 992 добавленных непарны 34 — 14 строк новой шапки
`command.rs`, 18 строк шапки нового модуля, пустой разделитель и строка `mod command_writes;` в
`lib.rs`.

Публичная поверхность сверена по rustdoc, собранному на базе и на ветке с `RUSTDOCFLAGS=-D
warnings`: в `openscl4_session` 116 страниц на обеих ревизиях, `all.html` совпадает побайтово, 107
из 116 общих страниц совпадают побайтово. Девять страниц отличаются только `Source`-ссылками: у
шести страниц имён из `command.rs` (`CommandError`, `CommandOutcome`, `DispatchError`,
`PresetFieldMismatch`, `CommandResult`, `SessionError`) номера строк сдвинулись на −964, у четырёх
страниц `lib.rs` (`IoStage`, `SessionError`, `SessionEvent`, `index.html`) — на +1; `SessionError`
входит в обе группы. `enum.SessionCommand.html` совпадает побайтово: все шесть методов
`pub(crate)`, rustdoc их не публикует. Девять страниц-редиректов (пять в `command/`, четыре в
`command_types/`) совпадают побайтово и ведут на прежние цели; новых редиректов нет — перенесённые
`WriteStep` и expectation-типы не реэкспортировались публично. Страниц исходников 9 на базе и 10 на
ветке: `command.rs.html` 210 050 → 100 096 байт, `lib.rs.html` 12 115 → 12 201 байт, добавилась
`command_writes.rs.html` (110 830 байт), остальные семь совпадают побайтово; `src-files.js`
пополнился новой страницей.

`docs/model-parity-1.2.json` не менялся: ссылок на `command.rs` в матрице нет, `--check` остаётся
зелёным (3 403/3 403: 3 231 `verified`, 172 `exception`).

Гейт на ветке (все шаги зелёные, логи в `D:\OpenSCL4-target\phase2-command-writetarget-split\gate`):

- `cargo fmt --all --check` — exit 0;
- `cargo test --locked -p openscl4-models -p openscl4-session` — **1 391 passed, 0 failed**, ровно
  столько же, сколько на базе (1 391 в §27);
- `cargo test --locked -p openscq30-lib -p openscq30-desktop` — **891 passed, 0 failed, 2 ignored**
  (doctests), столько же, сколько на базе (891 + 2 в §27);
- `cargo clippy --locked -p openscl4-models --all-targets -- -D warnings`,
  `cargo clippy --locked -p openscl4-session --all-targets -- -D warnings` и
  `cargo clippy --locked -p openscq30-lib -p openscq30-desktop -p openscq30-android --all-targets
-- -D warnings` — 0 предупреждений;
- `cargo build --locked -p openscq30-desktop --bin openscl4` — exit 0;
- `python -m unittest discover -s scripts/tests -v` — **113 тестов**, exit 0;
- `python scripts/model_parity_surfaces.py --check` — **green**, exit 0;
- `cargo doc --locked -p openscl4-session --no-deps` с `RUSTDOCFLAGS=-D warnings` — exit 0 на обеих
  ревизиях;
- `prettier --check --end-of-line auto docs/dedup-baseline.md` — OK.

Порог плана в 1 500 product-строк `command.rs` теперь проходит: после среза — 910 product-строк
(910 физических). Выше порога остаются пять product-файлов: `desktop/src/pilot/app_wiring.rs`
(2 701), `session/src/machine_impl.rs` (2 690), `models/src/driver.rs` (2 219),
`models/src/device_state.rs` (2 093) и `desktop/src/pilot/app_settings.rs` (2 079). Максимальный
product-файл `core/crates` — `machine_impl.rs` (2 690), общий максимум — `app_wiring.rs` (2 701).
Следующий кандидат по §Ф2 — `desktop/src/pilot/app_wiring.rs` (2 701, общий максимум) или
`session/src/machine_impl.rs` (2 690, максимум `core/crates`); `command.rs` порог больше не
превышает.

## 29. Ф2: десятый структурный split `session/src/machine_impl.rs` → `machine_protocol.rs`

Десятый PR фазы Ф2 плана дедупликации («разрезать god-файлы», `Refs #312`), продолжение
структурных split §6–§28: чистый структурный раскол `core/crates/session/src/machine_impl.rs` без
изменения поведения, публичного API и данных. Ветка `codex/phase2-machine-impl2-split`, worktree
`D:\OpenSCL4-wt\phase2-machine-impl2-split`, база `43f3259f8` (`origin/master` после §28, PR #400),
`CARGO_TARGET_DIR=D:\OpenSCL4-target\phase2-machine-impl2-split\check`.

§28 назвала следующим кандидатом `session/src/machine_impl.rs` (2 690 product-строк, максимум
`core/crates`). Перенесён связный блок peer/write/aux-методов — строки 1305–2520 (1 216 строк), от
doc-комментария `begin_peer_sync` до закрывающей `}` `mark_write_attempt`: 33 метода (`begin_peer_sync`,
`on_peer_list_frame`, `on_peer_action_frame`, `finish_peer_sync`, `resolve_peer_action`,
`finish_peer_sync_timeout`, `begin_peer_action`, `unidentified`, `send_write`,
`equalizer_ack_is_ambiguous`, `ack_write`, `reject_write`, `read_back`, `observe_write`,
`read_back_state`, `confirm_step`, `finish_write`, `finish_confirmed`, `observe_targeted`,
`finish_targeted`, `reject_targeted_snapshot`, `reject_targeted`, `continue_live_eq`,
`reply_deadline_for`, `decode_aux_read`, `aux_read_current`, `aux_read_back`, `aux_observe`,
`finish_aux`, `aux_mismatch`, `handle_aux_timeout`, `aux_read_timeout`, `mark_write_attempt`). В
`machine_impl.rs` остались шапка, `new`…`apply_evidence` (строки 1–1304), `terminal_command_error`,
`fail`, `stop_with`, `stop_powered_off`, `limit_to_recovery`, `limit_to_peer_deadline` и `transition`
(строки 2522–2690); `on_frame`, `on_timer`, `confirm_state`, `fail` и тела остальных оставшихся
методов не менялись, у пяти из них расширена только видимость. Ни одна строка не разрезана.

Блок дословно перенесён в новый приватный модуль
[`core/crates/session/src/machine_protocol.rs`](../core/crates/session/src/machine_protocol.rs) как
отдельный `impl SessionMachine`. Корень crate получил одну строку — `mod machine_protocol;` после
`mod machine_impl;` (`lib.rs`: 105 → 106 строк). Шапка нового модуля — 26 строк до первой строки
тела: doc-комментарий, 20 строк импорта 51 имени (1 `std`, 12 `openscl4_models`, 1
`openscl4_protocol`, 28 `crate::machine`, 9 `crate`), четыре пустых разделителя и
`impl SessionMachine {`. Шапка `machine_impl.rs` урезана с 32 до 26 строк до `impl`: импорт
85 имён → 65 (3 `std`, 2 `openscl4_diagnostics`, 13 `openscl4_models`, 4 `openscl4_protocol`,
`TransportError`, 33 `crate::machine`, 9 `crate`). В двух шапках 116 имён: все 85 прежних имён
сохранены, 31 из них общее (`Duration`, `DeviceState`, `DualConnectionsPeers`, `ModelDriver`,
`ModelError`, `D1301Setting`, `Frame`, 17 из `crate::machine` и семь из `crate`), 34 имени нужны
только `machine_impl.rs`, 20 — только `machine_protocol.rs`; новых зависимостей нет.

Строк видимости 29, и все они — только `fn` → `pub(super) fn` внутри приватных модулей: 24
перенесённых метода вызываются оставшимся кодом, пять оставшихся (`publish_peer_list`,
`drop_peer_list`, `apply_evidence`, `limit_to_peer_deadline`, `transition`) — перенесённым блоком;
`next_effect` уже был `pub`. Остальные девять перенесённых методов (`finish_peer_sync`,
`resolve_peer_action`, `reject_write`, `read_back_state`, `finish_confirmed`, `decode_aux_read`,
`finish_aux`, `aux_mismatch`, `aux_read_timeout`) остались приватными в новом модуле: их зовут
только методы перенесённого блока. Модуль `machine_protocol` приватный, поэтому эффективная
видимость не выходит за crate: новых публичных имён нет, rustdoc их не показывает.

Добавление `pub(super)` в 24 сигнатуры — единственное отличие перенесённого тела от базы: 18
сигнатур остались в одну строку, шесть (`on_peer_list_frame`, `on_peer_action_frame`,
`confirm_step`, `finish_write`, `observe_targeted`, `aux_read_current`) rustfmt переразбил на шесть
строк с переносом параметров и завершающей запятой (+5 строк каждая, итого +30). Остальные 1 192
строки блока побайтово равны базе. В `machine_impl.rs` пять оставшихся сигнатур получили
`pub(super)` в той же строке; 1 435 из 1 440 строк тела (базовые 34–1304 и 2522–2690) побайтово
равны базе, изменена только шапка и удалён пустой разделитель 2521.

| Метрика                                              |                      До |                 После |
| ---------------------------------------------------- | ----------------------: | --------------------: |
| `session/src/machine_impl.rs`, product-строки        |                   2 690 |                 1 467 |
| `session/src/machine_impl.rs`, физические строки     |                   2 690 |                 1 467 |
| `session/src/machine_protocol.rs`, product-строки    |                       — |                 1 273 |
| `session/src/machine_protocol.rs`, физические строки |                       — |                 1 273 |
| `core/crates`, product-строки                        |                  31 730 |                31 781 |
| `core/crates`, product-файлов / исходных файлов      |                67 / 133 |              68 / 134 |
| Всего, product-строки                                |                 105 544 |               105 595 |
| Максимальный product-файл `core/crates`              | `machine_impl.rs` 2 690 |     `driver.rs` 2 219 |
| Максимальный product-файл всего                      |   `app_wiring.rs` 2 701 | `app_wiring.rs` 2 701 |

Числа — `python scripts/dedup_metrics.py`. `machine_impl.rs` уменьшился на 1 223 product-строки:
1 216 перенесённых строк, удалённый пустой разделитель 2521 и шесть строк разницы шапки (32 → 26 до
`impl`). `machine_protocol.rs` — 1 273 product-строки: 1 216 перенесённых, 30 строк от шести
переразбитых сигнатур, 26 строк шапки (включая `impl SessionMachine {`) и закрывающая `}`.
`core/crates` вырос на 51 строку = 1 273 нового модуля − 1 223 у `machine_impl.rs` + строка
объявления в `lib.rs`. `lib`, `desktop/src/pilot` и `desktop/ui` не менялись.

Неизменность доказана поимённо скриптом сравнения по строкам. Блок базы 1305–2520 против тела
нового модуля (строки 27–1272): 1 192 строки совпадают побайтово, 24 строки сигнатур отличаются
только `pub(super)` (18 — в той же строке, шесть — переразбиты rustfmt), других отличий нет.
Оставшееся тело `machine_impl.rs` (базовые 34–1304 и 2522–2690) против нового файла: пять строк
`fn` → `pub(super) fn`, остальные 1 435 совпадают побайтово; шапка переписана, пустой разделитель
2521 удалён. Скрипт восстанавливает базовый `machine_impl.rs` побайтово: старая шапка (32 строки) и
`impl`, базовые 34–1304, тело нового модуля с обратной заменой 24 сигнатур на базовые, пустой
разделитель 2521 и базовые 2522–2690 — все 2 690 строк совпадают. `git diff --cached
--color-moved=zebra` распознаёт перенос как перемещённые блоки; поимённая сверка выше — точное
доказательство.

Публичная поверхность сверена по rustdoc на базе и на ветке с `RUSTDOCFLAGS=-D warnings`:
`cargo doc --locked -p openscl4-session --no-deps` завершился с exit 0 на обеих ревизиях. В
`openscl4_session` 116 страниц на обеих ревизиях; `all.html` совпадает побайтово. Из 116 общих
страниц 112 совпадают побайтово, четыре отличаются только `Source`-ссылками на `lib.rs`, где
номера строк сдвинулись на +1 из-за `mod machine_protocol;`: `enum.IoStage.html` (#48 → #49,
#49–58 → #50–59), `enum.SessionError.html` (#61 → #62, #62–83 → #63–84, #76 → #77, #79 → #80),
`enum.SessionEvent.html` (#90 → #91, #91–105 → #92–106) и `index.html` (#1–105 → #1–106). Ссылки
`SessionError` на `command.rs` (#897, #412) не сдвинулись. Остальные файлы rustdoc — 172 файла
`search.index`, `crates.js`, `help.html`, `settings.html`, `static.files`, `trait.impl`, `type.impl` —
совпадают побайтово; `src-files.js` пополнился новой страницей, страниц исходников 10 → 11:
`lib.rs.html` и `machine_impl.rs.html` изменены, добавилась `machine_protocol.rs.html`, остальные
восемь совпадают побайтово. Новых публичных имён, сигнатур и редиректов нет.

`docs/model-parity-1.2.json` не менялся: ссылок на `machine_impl.rs` в матрице нет, `--check`
остаётся зелёным (3 403/3 403: 3 231 `verified`, 172 `exception`).

Гейт на ветке (все шаги зелёные, логи в `D:\OpenSCL4-target\phase2-machine-impl2-split\gate`):

- `cargo fmt --all --check` — exit 0;
- `cargo test --locked -p openscl4-models -p openscl4-session` — **1 391 passed, 0 failed**, ровно
  столько же, сколько на базе (1 391 в §28);
- `cargo test --locked -p openscq30-lib -p openscq30-desktop` — **891 passed, 0 failed, 2 ignored**
  (doctests), столько же, сколько на базе (891 + 2 в §28);
- `cargo clippy --locked -p openscl4-models --all-targets -- -D warnings`,
  `cargo clippy --locked -p openscl4-session --all-targets -- -D warnings` и
  `cargo clippy --locked -p openscq30-lib -p openscq30-desktop -p openscq30-android --all-targets
-- -D warnings` — 0 предупреждений;
- `cargo build --locked -p openscq30-desktop --bin openscl4` — exit 0;
- `python -m unittest discover -s scripts/tests -v` — **113 тестов**, exit 0;
- `python scripts/model_parity_surfaces.py --check` — **green**, exit 0;
- `cargo doc --locked -p openscl4-session --no-deps` с `RUSTDOCFLAGS=-D warnings` — exit 0 на обеих
  ревизиях;
- `prettier --check --end-of-line auto docs/dedup-baseline.md` — OK.

Порог плана в 1 500 product-строк `machine_impl.rs` теперь проходит: после среза — 1 467
product-строк (1 467 физических); максимум `core/crates` — `models/src/driver.rs` (2 219), общий
максимум — `desktop/src/pilot/app_wiring.rs` (2 701). Выше порога остаются четыре product-файла:
`app_wiring.rs` (2 701), `driver.rs` (2 219), `models/src/device_state.rs` (2 093) и
`desktop/src/pilot/app_settings.rs` (2 079). Следующий кандидат по §Ф2 —
`desktop/src/pilot/app_wiring.rs` (2 701, общий максимум) или `models/src/driver.rs` (2 219,
максимум `core/crates`).

## 30. Ф2: одиннадцатый структурный split `models/src/driver.rs` → `driver_features.rs`

Одиннадцатый PR фазы Ф2 плана дедупликации («разрезать god-файлы», `Refs #312`), продолжение
структурных split §6–§29: чистый структурный раскол `core/crates/models/src/driver.rs` без
изменения поведения, публичного API и данных. Ветка `codex/phase2-driver-methods-split`, worktree
`D:\OpenSCL4-wt\phase2-driver-methods-split`, база `760aaef47` (`origin/master` после §29, PR #401),
`CARGO_TARGET_DIR=D:\OpenSCL4-target\phase2-driver-methods-split\check`.

§29 назвала следующим кандидатом `models/src/driver.rs` (2 219 product-строк). Перенесён связный
блок feature-методов — базовые строки 834–1747 (914 строк), от doc-комментария
`supports_ambient_noise_canceling_mode` до закрывающей `}` `spatial_audio_music_modes`: 39 методов
(`supports_ambient_noise_canceling_mode`, `ambient_transparency_modes`,
`supports_ambient_transparency_mode`, `dual_sound_mode_layout`, `is_dual_sound_mode_layout`,
`supports_ambient_mode`, `state_command`, `equalizer_bands`, `equalizer_command`,
`gaming_mode_command`, `equalizer_write_channels`, `auto_power_off_command`,
`auto_power_off_duration_count`, `equalizer_is_writable`, `volume_is_writable`,
`equalizer_write_requests`, `equalizer_reports_both_channels`, `equalizer_is_stereo`,
`equalizer_requires_connected_earbuds`, `equalizer_write_is_ack_only`,
`equalizer_expected_channels`, `equalizer_expected_state`, `button_supported`, `button_wire_id`,
`family_button_actions`, `family_button_ignores_enabled_flag`, `button_actions`,
`button_action_supported`, `paired_button_action_supported`, `call_button_supported`,
`call_button_action_supported`, `button_gesture_supported`, `button_packs_action_halves`,
`button_reports_enabled_flag`, `dual_button_actions`, `dual_button_action_supported`,
`button_enabled_flags`, `spatial_audio_modes`, `spatial_audio_music_modes`): поддержка режимов
звука, команды и параметры эквалайзера и автовыключения, проверки записываемости и ожидаемого
эквалайзера, таблицы кнопок и пространственного звука. В `driver.rs` остались шапка (20 строк до
`/// A driver selected…`), `enum ModelDriver` с `identify`…`has_paired_layout` (строки 21–825),
пустой разделитель 826 и `decode_state`…`equalizer_write_body` (строки 827–1297);
`identify`, `service_id`, `decode_state`, `apply_state_read`, `decode_a3954_state`,
`equalizer_write` и `equalizer_write_body` не менялись. В обоих файлах нет `#[cfg(test)]`-кода,
поэтому product- и физические строки совпадают.

Блок дословно перенесён в новый приватный модуль
[`core/crates/models/src/driver_features.rs`](../core/crates/models/src/driver_features.rs) как
отдельный `impl ModelDriver`. Корень crate получил одну строку — `mod driver_features;` после
`mod driver;` (`lib.rs`: 1 613 → 1 614 строк). Шапка нового модуля — 18 строк до первой строки
тела: doc-комментарий, 14 строк импорта (52 имени из `crate` и отдельный `use crate::ModelDriver;`),
пустой разделитель и `impl ModelDriver {`. Шапка `driver.rs` урезана с 27 до 20 строк до
`/// A driver selected…`, импорт — с 111 до 86 имён (24 → 17 строк). В двух шапках 139
импортированных имён: 86 в `driver.rs` и 53 в `driver_features.rs`; все 111 прежних имён
сохранены, 27 из них общие, 59 только в `driver.rs`, 25 только в новом модуле, плюс `ModelDriver`
в новом модуле (в `driver.rs` enum объявлен локально). Новых зависимостей нет.

Строк видимости 0: все 39 перенесённых методов уже были `pub`/`pub const fn`, а вызываемые между
двумя `impl`-блоками методы (`capabilities`, `equalizer_write`, `ambient_noise_canceling_modes` и
другие) тоже публичные; ни одного `pub(super)`/`pub(crate)` не добавлено. Приватный
`decode_a3954_state` и остальные тела не затронуты. Модуль `driver_features` приватный, поэтому
новых публичных имён и путей нет: методы остаются на `ModelDriver` с теми же сигнатурами.

Неизменность доказана поимённо скриптом сравнения по строкам. Блок базы 834–1747 против тела
нового модуля (строки 19–932): все 914 строк совпадают побайтово. Остальное тело `driver.rs`
после новой шапки (20 строк) побайтово равно базовым строкам 28–833 и 1749–2219; шапка
переписана (27 → 20 строк), пустой разделитель 1748 удалён. Обратная сборка — базовая шапка
(27 строк), базовые 28–833, тело нового модуля (914 строк), пустой разделитель 1748 и базовые
1749–2219 — даёт базовый `driver.rs` байт-в-байт (2 219 строк). `git diff --cached
--color-moved=zebra` распознаёт перенос как перемещённые блоки; поимённая сверка выше — точное
доказательство.

Публичная поверхность сверена по rustdoc на базе и на ветке. `cargo doc --locked -p openscl4-models
--no-deps` с `RUSTDOCFLAGS=-D warnings` завершается exit 101 на обеих ревизиях из-за единственного
уже существующего предупреждения `private_intra_doc_links`: `has_paired_layout` ссылается на
приватный `dual_with_peers` (на базе `driver.rs:813:11`, на ветке `driver.rs:806:11`); новых
предупреждений нет. Без `-D warnings` — exit 0 на обеих ревизиях и по одному тому же
предупреждению. В `openscl4_models` 1 011 страниц на обеих ревизиях; `all.html` совпадает
побайтово; 1 006 из 1 011 общих страниц совпадают побайтово. Четыре страницы отличаются только
сдвигом `Source`-ссылок в `lib.rs` на +1 из-за `mod driver_features;`: `index.html` (#1–1613 →
#1–1614), `constant.LEGACY_CUSTOM_PRESET_ID.html` (#63 → #64), `type.WireRequest.html` (#316 →
#317), `type.WireRequests.html` (#319 → #320). Пятая, `enum.ModelDriver.html`, отличается только
`Source`-ссылками и группировкой: все 77 методов и 40 вариантов на месте, их объявления и
doc-комментарии после вычета `Source`-ссылок совпадают; 39 перенесённых методов теперь ссылаются
на `driver_features.rs` и собраны во втором блоке `impl ModelDriver` (якорь `impl-ModelDriver-1`),
поэтому их порядок на странице изменился; сигнатур и публичных имён не изменилось. Вне страниц
crate: `src-files.js` получил новую страницу, `src/openscl4_models/driver_features.rs.html`
добавлена (51 → 52 страницы исходников), `src/openscl4_models/driver.rs.html` и
`src/openscl4_models/lib.rs.html` изменены; в `search.index` 217 файлов на обеих ревизиях, 215 из
216 общих совпадают побайтово, `root.js` изменён и один старый шард заменён одним новым. Всего
файлов rustdoc 1 339 → 1 340: 1 338 общих, 9 отличаются, добавлена одна страница исходника,
заменён один search-шард. `crates.js`, `help.html`, `settings.html`, `.lock`, `static.files`,
`trait.impl` и `type.impl` совпадают побайтово.

Публичная матрица паритета меняет одну ссылку: `availabilitySource` в
`docs/model-parity-1.2.json` переведён с
`core/crates/models/src/driver.rs::equalizer_is_writable` на
`core/crates/models/src/driver_features.rs::equalizer_is_writable`, и та же строка-ожидание
обновлена в `scripts/tests/test_model_parity.py` — матрица цитирует перенесённый символ. Остальные
данные матрицы не менялись. `python scripts/model_parity_surfaces.py --check` — green
(3 403/3 403: 3 231 `verified`, 172 `exception`, 0 blocking); `docs/model-parity-fill-a3954.md`
по-прежнему называет `driver.rs` для оставшегося `decode_a3954_state`.

Гейт на ветке (логи в `D:\OpenSCL4-target\phase2-driver-methods-split\gate`):

- `cargo fmt --all --check` — exit 0;
- `cargo test --locked -p openscl4-models -p openscl4-session` — **1 391 passed, 0 failed**, ровно
  столько же, сколько на базе (1 391 в §29);
- `cargo test --locked -p openscq30-lib -p openscq30-desktop` — **891 passed, 0 failed, 2 ignored**
  (doctests), столько же, сколько на базе (891 + 2 в §29);
- `cargo clippy --locked -p openscl4-models --all-targets -- -D warnings`,
  `cargo clippy --locked -p openscl4-session --all-targets -- -D warnings` и
  `cargo clippy --locked -p openscq30-lib -p openscq30-desktop -p openscq30-android --all-targets
-- -D warnings` — 0 предупреждений;
- `cargo build --locked -p openscq30-desktop --bin openscl4` — exit 0;
- `python -m unittest discover -s scripts/tests -v` — **113 тестов**, exit 0;
- `python scripts/model_parity_surfaces.py --check` — **green**, exit 0;
- `cargo doc --locked -p openscl4-models --no-deps` — exit 0 на обеих ревизиях с одним прежним
  предупреждением; с `RUSTDOCFLAGS=-D warnings` — exit 101 на обеих из-за того же
  предупреждения `private_intra_doc_links`, новых предупреждений нет;
- `prettier --check --end-of-line auto docs/dedup-baseline.md` — OK.

| Метрика                                            |                    До |                   После |
| -------------------------------------------------- | --------------------: | ----------------------: |
| `models/src/driver.rs`, product-строки             |                 2 219 |                   1 297 |
| `models/src/driver.rs`, физические строки          |                 2 219 |                   1 297 |
| `models/src/driver_features.rs`, product-строки    |                     — |                     933 |
| `models/src/driver_features.rs`, физические строки |                     — |                     933 |
| `core/crates`, product-строки                      |                31 781 |                  31 793 |
| `core/crates`, product-файлов / исходных файлов    |              68 / 134 |                69 / 135 |
| Всего, product-строки                              |               105 595 |                 105 607 |
| Максимальный product-файл `core/crates`            |     `driver.rs` 2 219 | `device_state.rs` 2 093 |
| Максимальный product-файл всего                    | `app_wiring.rs` 2 701 |   `app_wiring.rs` 2 701 |

Числа — `python scripts/dedup_metrics.py`. `driver.rs` уменьшился на 922 product-строки: 914
перенесённых строк, удалённый пустой разделитель 1748 и семь строк разницы шапки (27 → 20).
`driver_features.rs` — 933 product-строки: 914 перенесённых, 18 строк шапки (включая
`impl ModelDriver {`) и закрывающая `}`. `core/crates` вырос на 12 строк = 933 нового модуля − 922
у `driver.rs` + строка объявления в `lib.rs`. `lib`, `desktop/src/pilot` и `desktop/ui` не
менялись.

Порог плана в 1 500 product-строк `driver.rs` теперь проходит: после среза — 1 297 product-строк
(1 297 физических). Выше порога остаются три product-файла: `desktop/src/pilot/app_wiring.rs`
(2 701), `models/src/device_state.rs` (2 093) и `desktop/src/pilot/app_settings.rs` (2 079).
Максимум `core/crates` — `models/src/device_state.rs` (2 093), общий максимум — `app_wiring.rs`
(2 701). Следующий кандидат по §Ф2 — `desktop/src/pilot/app_wiring.rs` (2 701, общий максимум) или
`models/src/device_state.rs` (2 093, максимум `core/crates`); `machine_impl.rs` — 1 467, `driver.rs`
— 1 297.

## 31. Ф2: двенадцатый структурный split `models/src/device_state.rs` → `device_state_sound.rs`

Двенадцатый PR фазы Ф2 плана дедупликации («разрезать god-файлы», `Refs #312`), продолжение
структурных split §6–§30: чистый структурный раскол `core/crates/models/src/device_state.rs` без
изменения поведения, публичного API и данных. Ветка `codex/phase2-device-state-methods-split`,
worktree `D:\OpenSCL4-wt\phase2-device-state-methods-split`, база
`d5830a6ddcb021321bdb17c26116eb9c97724c7c` (`origin/master` после #402),
`CARGO_TARGET_DIR=D:\OpenSCL4-target\phase2-device-state-methods-split\check`.

§30 назвала кандидатом `models/src/device_state.rs` (2 093 product-строки, максимум `core/crates`).
Перенесён связный блок sound-mode/ANC-методов — базовые строки 425–1141 (717 строк), от
doc-комментария `sound_mode_setting` до закрывающей `}` `anc_personalized_to_ear_canal_matches`:
40 методов (`sound_mode_setting`, `sound_mode_write`, `ambient_sound_mode_write`,
`sound_modes_write`, `ambient_sound_mode_block`, `ambient_noise_canceling_mode`,
`ambient_noise_canceling_write_steps`, `ambient_transparency_mode`,
`ambient_transparency_write_steps`, `managed_sound_mode_value`, `managed_sound_mode_write`,
`managed_sound_mode_matches`, `managed_adaptive_noise_canceling_level`, `single_press_action`,
`a3959_sound_mode_write`, `a3959_sound_modes`, `a3959_submode_writes`, `a3959_submode_write`,
`a3959_submode_write_target`, `a3959_submode_controls_match`, `a3959_submode_matches`,
`a3959_submode_observed`, `a3004_sound_mode_write`, `wearing_detection_write`, `touch_tone_write`,
`low_battery_prompt_write`, `wearing_tone_write`, `ambient_sound_prompt_write`,
`dual_connections_write`, `extended_sound_mode_write`, `extended_submode_write`,
`extended_submode_writes`, `extended_submode_write_target`, `extended_submode_controls_match`,
`extended_submode_matches`, `extended_submode_observed`, `extended_adaptive_noise_canceling`,
`extended_wind_noise_detected`, `anc_personalized_to_ear_canal_write`,
`anc_personalized_to_ear_canal_matches`). В `device_state.rs` остались шапка, `struct DeviceState`
(строки 20–138), `impl DeviceState` с `with_identity_firmware`…`reports_equalizer_channels`
(строки 140–418) и `button_action`…`ambient_sound_mode_cycle_matches` (строки 420–1236);
`button_*`, `equalizer_*`, `decode`-helpers и свободные функции `band_byte`, `band_gain`,
`apply_drc` не менялись. В обоих файлах нет `#[cfg(test)]`-кода, поэтому product- и физические
строки совпадают.

Блок дословно перенесён в новый приватный модуль
[`core/crates/models/src/device_state_sound.rs`](../core/crates/models/src/device_state_sound.rs)
как отдельный `impl DeviceState`. Корень crate получил одну строку — `mod device_state_sound;`
после `mod device_state;` (`lib.rs`: 1 614 → 1 615 строк). Шапка нового модуля — 11 строк до
первого метода: doc-комментарий, 7 строк импорта 30 имён из `crate` (включая `DeviceState`),
пустой разделитель и `impl DeviceState {`. Шапка `device_state.rs` урезана с 24 до 19 строк до
`/// State reported…`, импорт — с 93 до 71 имени (21 → 16 строк). В двух шапках 101 импортированное
имя: 71 в `device_state.rs` и 30 в `device_state_sound.rs`; все 93 прежних имени сохранены, семь
из них общие (`ModelDriver`, `ModelError`, `SoundMode`, `SoundModeControls`, `a3953`, `a3955`,
`d1202`), 64 только в `device_state.rs`, 22 только в новом модуле, плюс `DeviceState` в новом
модуле (в `device_state.rs` struct объявлен локально). Новых зависимостей нет.

Строк видимости 0: все 40 перенесённых методов уже были `pub fn`; вызываемые между двумя
`impl`-блоками методы тоже публичные; ни одного `pub(super)`/`pub(crate)` не добавлено. Модуль
`device_state_sound` приватный, поэтому новых публичных имён и путей нет: методы остаются на
`DeviceState` с теми же сигнатурами.

Неизменность доказана поимённо скриптом сравнения по строкам. Тело нового модуля (строки 12–728)
против базовых 425–1141: все 717 строк совпадают побайтово. Оставшееся тело `device_state.rs`
после новой шапки (строки 20–1370) побайтово равно базовым строкам 25–424 и 1143–2093 (400 + 951
строка); шапка переписана (24 → 19 строк), пустой разделитель 1142 удалён. Обратная сборка —
базовая шапка (24 строки), базовые 25–424, тело нового модуля (717 строк), пустой разделитель
1142 и базовые 1143–2093 — даёт базовый `device_state.rs` байт-в-байт (2 093 строки). `git diff
--cached --color-moved=zebra` распознаёт перенос как перемещённые блоки; поимённая сверка выше —
точное доказательство.

Публичная поверхность сверена по rustdoc на базе и ветке. `cargo doc --locked -p openscl4-models
--no-deps` с `RUSTDOCFLAGS=-D warnings` завершается exit 101 на обеих ревизиях из-за единственного
уже существующего предупреждения `private_intra_doc_links`: `has_paired_layout` ссылается на
приватный `dual_with_peers` (`driver.rs:806:11` на обеих ревизиях); новых предупреждений нет. Без
`-D warnings` — exit 0 на обеих ревизиях и по одному тому же предупреждению. В `openscl4_models`
1 011 страниц на обеих ревизиях; 1 006 из 1 011 общих страниц совпадают побайтово. Четыре
страницы отличаются только сдвигом `Source`-ссылок в `lib.rs` на +1 из-за
`mod device_state_sound;`: `index.html` (#1–1614 → #1–1615),
`constant.LEGACY_CUSTOM_PRESET_ID.html` (#64 → #65), `type.WireRequest.html` (#317 → #318),
`type.WireRequests.html` (#320 → #321). Пятая, `struct.DeviceState.html`, отличается только
`Source`-ссылками и группировкой: все 106 методов на месте, их объявления и doc-комментарии после
вычета `Source`-ссылок совпадают; 40 перенесённых методов теперь ссылаются на
`device_state_sound.rs` и собраны во втором блоке `impl DeviceState` (якорь `impl-DeviceState-1`),
поэтому их порядок на странице изменился; сигнатур и публичных имён не изменилось. Вне страниц
crate: `src-files.js` получил новую страницу,
`src/openscl4_models/device_state_sound.rs.html` добавлена (52 → 53 страницы исходников),
`src/openscl4_models/device_state.rs.html` и `src/openscl4_models/lib.rs.html` изменены; в
`search.index` 217 файлов на обеих ревизиях, 216 общих, 215 из них совпадают побайтово, `root.js`
изменён и один старый шард заменён одним новым. Всего файлов rustdoc 1 340 → 1 341: 1 339 общих,
9 отличаются, добавлена одна страница исходника, заменён один search-шард. `crates.js`,
`help.html`, `settings.html`, `.lock`, `static.files`, `trait.impl` и `type.impl` совпадают
побайтово.

Публичная матрица паритета меняет только пути у пяти ссылок: поле `outbound` у
`ambient_transparency_write_steps` (4 вхождения) и `a3959_submode_writes` (1 вхождение) переведено
с `core/crates/models/src/device_state.rs::…` на
`core/crates/models/src/device_state_sound.rs::…`; остальные данные матрицы не менялись.
`python scripts/model_parity_surfaces.py --check` — green (3 403/3 403: 3 231 `verified`,
172 `exception`, 0 blocking).

Гейт на ветке (логи в `D:\OpenSCL4-target\phase2-device-state-methods-split\gate`):

- `cargo fmt --all --check` — exit 0;
- `cargo test --locked -p openscl4-models -p openscl4-session` — **1 391 passed, 0 failed**, ровно
  столько же, сколько на базе (1 391 в §30);
- `cargo test --locked -p openscq30-lib -p openscq30-desktop` — **891 passed, 0 failed, 2 ignored**
  (doctests), столько же, сколько на базе (891 + 2 в §30);
- `cargo clippy --locked -p openscl4-models -p openscl4-session --all-targets -- -D warnings` и
  `cargo clippy --locked -p openscq30-lib -p openscq30-desktop -p openscq30-android --all-targets
-- -D warnings` — 0 предупреждений;
- `cargo build --locked -p openscq30-desktop --bin openscl4` — exit 0;
- `python -m unittest discover -s scripts/tests -v` — **113 тестов**, exit 0;
- `python scripts/model_parity_surfaces.py --check` — **green**, exit 0;
- `cargo doc --locked -p openscl4-models --no-deps` — exit 0 на обеих ревизиях с одним прежним
  предупреждением; с `RUSTDOCFLAGS=-D warnings` — exit 101 на обеих из-за того же
  предупреждения `private_intra_doc_links`, новых предупреждений нет;
- `prettier --check --end-of-line auto docs/dedup-baseline.md` — OK.

| Метрика                                            |                      До |                   После |
| -------------------------------------------------- | ----------------------: | ----------------------: |
| `models/src/device_state.rs`, product-строки       |                   2 093 |                   1 370 |
| `models/src/device_state.rs`, физические строки    |                   2 093 |                   1 370 |
| `models/src/device_state_sound.rs`, product-строки |                       — |                     729 |
| `models/src/device_state_sound.rs`, физ. строки    |                       — |                     729 |
| `core/crates`, product-строки                      |                  31 793 |                  31 800 |
| `core/crates`, product-файлов / исходных файлов    |                69 / 135 |                70 / 136 |
| Всего, product-строки                              |                 105 607 |                 105 614 |
| Максимальный product-файл `core/crates`            | `device_state.rs` 2 093 | `machine_impl.rs` 1 467 |
| Максимальный product-файл всего                    |   `app_wiring.rs` 2 701 |   `app_wiring.rs` 2 701 |

Числа — `python scripts/dedup_metrics.py`. `device_state.rs` уменьшился на 723 product-строки: 717
перенесённых строк, удалённый пустой разделитель 1142 и пять строк разницы шапки (24 → 19).
`device_state_sound.rs` — 729 product-строк: 717 перенесённых, 11 строк шапки (включая
`impl DeviceState {`) и закрывающая `}`. `core/crates` вырос на 7 строк = 729 нового модуля − 723
у `device_state.rs` + строка объявления в `lib.rs`. `lib`, `desktop/src/pilot` и `desktop/ui` не
менялись.

Порог плана в 1 500 product-строк `device_state.rs` теперь проходит: после среза — 1 370
product-строк (1 370 физических). Выше порога остаются два product-файла:
`desktop/src/pilot/app_wiring.rs` (2 701) и `desktop/src/pilot/app_settings.rs` (2 079).
Максимум `core/crates` — `session/src/machine_impl.rs` (1 467), общий максимум —
`app_wiring.rs` (2 701). Следующий кандидат по §Ф2 — `desktop/src/pilot/app_wiring.rs` (2 701,
общий максимум) или `desktop/src/pilot/app_settings.rs` (2 079); `device_state.rs` — 1 370,
`driver.rs` — 1 297.

## 32. Ф2: структурный split `desktop/src/pilot/app_wiring.rs` → `app_wiring_backend.rs`

Очередной PR фазы Ф2 плана дедупликации («разрезать god-файлы», `Refs #312`), продолжение
структурных split §6–§30: чистый структурный раскол `desktop/src/pilot/app_wiring.rs` без изменения
поведения, публичного API и UI. Ветка `codex/phase2-app-wiring-split`, worktree
`D:\OpenSCL4-wt\phase2-app-wiring-split`, база `d5830a6ddcb021321bdb17c26116eb9c97724c7c`
(`origin/master` после #402, PR #401), `CARGO_TARGET_DIR=D:\OpenSCL4-target\phase2-app-wiring-split\check`.

§30 назвала следующим кандидатом `desktop/src/pilot/app_wiring.rs` (2 701 product-строк). Перенесён
связный блок — базовые строки 783–2139 (1 357 строк): весь `impl Backend` (от `impl Backend {` до
закрывающей `}` `shutdown`) и следующая функция `install_actions` до её закрывающей `}`. В
`app_wiring.rs` остались только шапка модуля, интерфейс и точка входа (`run`, `start`, `stop`,
`dispatch*`, tray-обработчики), список устройств `AppDevices` с `CardTarget`, объявление `Backend` и
свободные помощники публикации состояния и отпечатков (строки 1–782 и 2140–2701 базы, кроме вызова
`install_actions`). В `app_wiring.rs` нет кода под `#[cfg(test)]` до `mod tests`, поэтому
product-строки до среза совпадают с физическими; после среза `mod tests` остался на месте.

Блок дословно перенесён в новый приватный модуль
[`desktop/src/pilot/app_wiring_backend.rs`](../desktop/src/pilot/app_wiring_backend.rs), объявленный
внутри `app_wiring.rs` как `#[path = "app_wiring_backend.rs"] mod backend;`. Это дочерний приватный
модуль, поэтому он видит приватные поля `Backend`, `AppDevices` и свободные помощники родителя
через `super`; новых зависимостей нет. Шапка нового модуля — 34 строки до `impl Backend {`:
doc-комментарий, явные импорты и пустой разделитель. Импорты `app_wiring.rs` урезаны до
используемых родителем; `app_library` получил `self` в `use super::{...}`, чтобы две строки
перенесённого кода `super::app_library::LibraryRequest::...` остались байт-в-байт прежними.

Строк видимости 10: `pub(super)` получили девять методов `Backend` (`begin`, `on_event`, `publish`,
`keep_title_bar`, `reopen`, `close_requested`, `show_window`, `quit`, `shutdown`) и функция
`install_actions` — ровно те входы, которые вызывает родитель или тесты. Остальные 1 347 строк
блока перенесены без изменений; эффективная область видимости не расширена, так как `backend` —
приватный дочерний модуль `app_wiring`. `Backend`, `AppDevices`, `CardTarget`, `UNAVAILABLE_CARD`
и свободные помощники остались на прежних местах и с прежними путями; `pub(super)`-элементы
`app_wiring` (`interface`, `interface_from`, `run`, `stop`, `firmware_text`, `storage_model`) не
менялись. Публичный API `desktop` не изменился: `app_wiring` и новый модуль приватны внутри
`pub mod pilot`, публичных имён и путей не добавлено и не удалено. Модуль тестов и все пути
`pilot::app_wiring::tests::*` сохранены; тестов не убавилось. В `mod tests` добавлены три явные
строки импорта (`crate::Actions`, `crate::ControlSide`, `crate::pilot::banner::{self, RetryAction,
tone_of_outcome}`), потому что раньше эти имена приходили через `use super::*` из шапки
родителя; тело тестов не менялось.

Неизменность доказана поимённо скриптом сравнения по строкам. Тело нового модуля против базовых
строк 783–2139: 1 347 строк совпадают побайтово, 10 отличаются только добавленным `pub(super) `.
В `app_wiring.rs` все строки после шапки до `#[cfg(test)]` совпадают с базовыми 117–782 и
2140–2701, кроме `backend::install_actions(window);` (было `install_actions(window);`) и одного
пустого разделителя, схлопнутого `rustfmt` на стыке; шапка переписана (импорты), добавлено
объявление `mod backend;`. `git diff --cached --color-moved=zebra` распознаёт перенос как
перемещённые блоки.

Гейт на ветке (логи в `D:\OpenSCL4-target\phase2-app-wiring-split\gate`):

- `cargo fmt --all --check` — exit 0;
- `cargo test --locked -p openscq30-lib -p openscq30-desktop` — **891 passed, 0 failed, 2 ignored**
  (doctests), столько же, сколько на базе (891 + 2 в §30);
- `cargo test --locked -p openscl4-models -p openscl4-session` — **1 391 passed, 0 failed**, ровно
  столько же, сколько на базе (1 391 в §30);
- `cargo clippy --locked -p openscq30-lib -p openscq30-desktop -p openscq30-android --all-targets
-- -D warnings` — 0 предупреждений;
- `cargo build --locked -p openscq30-desktop --bin openscl4` — exit 0;
- `python -m unittest discover -s scripts/tests -v` — **113 тестов**, exit 0;
- `python scripts/model_parity_surfaces.py --check` — **green**, exit 0;
- `prettier --check --end-of-line auto docs/dedup-baseline.md` — OK;
- UIA не запускался: UI (`desktop/ui`), Slint-типы и поведение не менялись, это чистый перенос
  product-кода без изменения логики.

| Метрика                                                      |                    До |                   После |
| ------------------------------------------------------------ | --------------------: | ----------------------: |
| `desktop/src/pilot/app_wiring.rs`, product-строки            |                 2 701 |                   1 342 |
| `desktop/src/pilot/app_wiring.rs`, физические строки         |                11 051 |                   9 695 |
| `desktop/src/pilot/app_wiring_backend.rs`, product-строки    |                     — |                   1 391 |
| `desktop/src/pilot/app_wiring_backend.rs`, физические строки |                     — |                   1 391 |
| `desktop/src/pilot`, product-строки                          |                15 032 |                  15 064 |
| `desktop/src/pilot`, product-файлов / исходных файлов        |               21 / 22 |                 22 / 23 |
| Всего, product-строки                                        |               105 607 |                 105 639 |
| Максимальный product-файл `desktop/src/pilot`                | `app_wiring.rs` 2 701 | `app_settings.rs` 2 079 |
| Максимальный product-файл всего                              | `app_wiring.rs` 2 701 | `device_state.rs` 2 093 |

Числа — `python scripts/dedup_metrics.py`. `app_wiring.rs` уменьшился на 1 359 product-строк
(1 357 перенесённых и −2 строки шапки, объявления `mod backend;` и схлопнутого разделителя);
`app_wiring_backend.rs` — 1 391 product-строка (1 357 перенесённых и 34 строки шапки).
`desktop/src/pilot` вырос на 32
product-строки и на один файл; `lib`, `core/crates` и `desktop/ui` не менялись. Порог плана в
1 500 product-строк `app_wiring.rs` теперь проходит (1 342); выше порога остаются два
product-файла: `models/src/device_state.rs` (2 093) и `desktop/src/pilot/app_settings.rs` (2 079).
Общий максимум теперь `device_state.rs` (2 093), максимум `desktop/src/pilot` — `app_settings.rs`
(2 079).

## 33. Ф2: четырнадцатый структурный split `desktop/src/pilot/app_settings.rs` → `app_settings/requests.rs` и `app_settings/pages.rs`

Четырнадцатый PR фазы Ф2 плана дедупликации («разрезать god-файлы», `Refs #312`), продолжение
структурных split §6–§30: чистый структурный раскол `desktop/src/pilot/app_settings.rs` без
изменения поведения, UI и публичного API. Ветка `codex/phase2-app-settings-split`, worktree
`D:\OpenSCL4-wt\phase2-app-settings-split`, база `d5830a6dd` (`origin/master` после §30, PR #402),
`CARGO_TARGET_DIR=D:\OpenSCL4-target\phase2-app-settings-split\check`.

§30 назвала следующими кандидатами `desktop/src/pilot/app_wiring.rs` (2 701) и
`models/src/device_state.rs` (2 093); этот PR берёт третий product-файл выше порога —
`desktop/src/pilot/app_settings.rs` (2 079 product-строк). Файл разрезан на два связных приватных
подмодуля в `desktop/src/pilot/app_settings/`; `pilot/mod.rs` не менялся, потому что подмодули
объявлены в самом `app_settings.rs` (`mod pages; mod requests;`).

Перенесённый блок 1 — базовые строки 57–262 (206 строк), от doc-комментария `SettingRequest` до
закрывающей `}` `impl CaseFeature`: типы запросов и их перевод в команды (`SettingRequest`,
`RowEdit`, `impl SettingRequest` с `setting`, `subject`, `area`, `command`, `SettingCommand`,
`catalog_command`, `edit_value`, `CaseFeature` и `impl CaseFeature::apply`). Блок лежит в
[`desktop/src/pilot/app_settings/requests.rs`](../desktop/src/pilot/app_settings/requests.rs):
220 product-строк (10 строк шапки: doc-комментарий, 6 импортов и два пустых разделителя; 210 строк
тела). Второй блок — базовые строки 1594–2078 (485 строк), от doc-комментария `catalog_groups` до
закрывающей `}` `ldac_availability`: группировка каталога, строки About, построители
`SettingsPanel`/`SettingRow`, подписи и availability, быстрые переключатели (`catalog_groups`,
`information_rows`, `page_groups`, `setting_group_of`, `side_matches`, `panel_row_ids`,
`split_catalog_panels`, `displayed_label`, `LIMIT_HIGH_VOLUME_IDS`, `MODE_CYCLE_IDS`,
`setting_id_str`, `Side`, `family_setting_id`, `button_side`, `case_language_index`, `row_label`,
`toggle_row`, `select_row`, `list_row`, `action_row`, `info_row`, `available_quick_toggle_ids`,
`quick_toggles`, `quick_toggle_view`, `ldac_availability`). Он лежит в
[`desktop/src/pilot/app_settings/pages.rs`](../desktop/src/pilot/app_settings/pages.rs):
501 product-строка (13 строк шапки: doc-комментарий, 9 импортов и пустые разделители; 488 строк
тела).

В `app_settings.rs` остались шапка, типы `Blocked`/`PeerSlot`, `READOUT_ATTEMPTS`, `SettingsBinding`
с методами жизненного цикла, страниц, отчётов, целенаправленных чтений и обработчиков, а также
`TargetedReport`, `ReadoutReport`, `submit_sleep_audio`, `state_of` и весь `#[cfg(test)] mod tests`.
Файл: 3 568 → 2 888 физических строк, 2 079 → 1 399 product-строк. Порог плана в 1 500 product-строк
пройден. Шапка `app_settings.rs` урезана: импорты, нужные только перенесённым блокам, ушли в новые
модули; добавлены `mod pages; mod requests;`, `pub(super) use` для прежних точек входа
(`available_quick_toggle_ids`, `catalog_groups`, `information_rows`, `page_groups`, `quick_toggles`,
`CaseFeature`, `RowEdit`, `SettingRequest`) и приватные `use` для помощников, вызываемых из
`impl SettingsBinding` (`Side`, `action_row`, `button_side`, `case_language_index`,
`displayed_label`, `family_setting_id`, `ldac_availability`, `list_row`, `panel_row_ids`,
`select_row`, `setting_group_of`, `setting_id_str`, `side_matches`, `split_catalog_panels`,
`toggle_row`, `SettingCommand`). Ни один вызов, сигнатура или тело логики не менялись.

Неизменность доказана поимённо скриптом сравнения по строкам (лог
`D:\OpenSCL4-target\phase2-app-settings-split\gate\structural-check.log`). Тела новых модулей
совпадают с базовыми срезами построчно, кроме: 27 изменений видимости, одного пути
`super::app_wiring` → `super::super::app_wiring` в `information_rows` и переноса строк rustfmt в
двух сигнатурах (`SettingRequest::command`, `page_groups`) из-за удлинения квалификатора
видимости; заголовки и закрывающие скобки не менялись. В `requests.rs` 7 изменений видимости:
`SettingRequest`, `RowEdit`, `CaseFeature` и `subject` — `pub(super)` → `pub(in crate::pilot)`,
`area`, `command` и `SettingCommand` — приватные → `pub(super)`; в `pages.rs` 20:
`catalog_groups`, `information_rows`, `page_groups`, `available_quick_toggle_ids`, `quick_toggles`
— `pub(super)` → `pub(in crate::pilot)`, а 15 приватных помощников (`setting_group_of`,
`side_matches`, `panel_row_ids`, `split_catalog_panels`, `displayed_label`, `setting_id_str`,
`Side`, `family_setting_id`, `button_side`, `case_language_index`, `toggle_row`, `select_row`,
`list_row`, `action_row`, `ldac_availability`) — `pub(super)`. Это синтаксические послабления на
границе приватных подмодулей: наружу подмодули не экспортируются, приватные помощники остаются
приватными внутри `app_settings` (импортированы туда приватно), а бывшие `pub(super)` точки входа
вернулись в `app_settings` тем же `pub(super) use`, поэтому эффективная видимость и пути
сохранены. Остальная часть `app_settings.rs` (всё от `Blocked` до `state_of` и весь блок тестов)
побайтово равна базовым строкам 264–1593 и 2080–3568; ни одного нового `pub(crate)`/`pub`, ни
новых имён или путей нет.

Публичная поверхность crate не изменилась: модуль `app_settings` остаётся приватным
(`mod app_settings;` в `pilot/mod.rs` не тронут), внешние потребители
(`app_wiring.rs` — `CaseFeature`, `RowEdit`, `SettingsBinding`, `information_rows`;
`app_modes.rs` — `page_groups`; `banner.rs` — `SettingRequest`; `pilot/mod.rs` — `ReadoutReport`)
видят те же имена и сигнатуры через прежний путь `crate::pilot::app_settings::*`. Публичный API
diff — 0; тесты `pilot::app_settings::tests` не менялись и остались на месте.

Гейт на ветке (логи в `D:\OpenSCL4-target\phase2-app-settings-split\gate`):

- `cargo fmt --all --check` — exit 0;
- `cargo test --locked -p openscq30-lib -p openscq30-desktop` — **891 passed, 0 failed, 2 ignored**
  (doctests), столько же, сколько на базе;
- `cargo test --locked -p openscl4-models -p openscl4-session` — **1 391 passed, 0 failed**;
- `cargo clippy --locked -p openscq30-lib -p openscq30-desktop -p openscq30-android --all-targets
-- -D warnings` — exit 0, 0 предупреждений;
- `cargo build --locked -p openscq30-desktop --bin openscl4` — exit 0;
- `python -m unittest discover -s scripts/tests -v` — **113 тестов**, exit 0;
- `python scripts/model_parity_surfaces.py --check` — **green**, exit 0;
- UIA не запускался: перенос чисто структурный, UI, разметка, тексты и поведение не менялись.

| Метрика                                                         |                    До |                 После |
| --------------------------------------------------------------- | --------------------: | --------------------: |
| `desktop/src/pilot/app_settings.rs`, product-строки             |                 2 079 |                 1 399 |
| `desktop/src/pilot/app_settings.rs`, физические строки          |                 3 568 |                 2 888 |
| `desktop/src/pilot/app_settings/requests.rs`, product-строки    |                     — |                   220 |
| `desktop/src/pilot/app_settings/requests.rs`, физические строки |                     — |                   220 |
| `desktop/src/pilot/app_settings/pages.rs`, product-строки       |                     — |                   501 |
| `desktop/src/pilot/app_settings/pages.rs`, физические строки    |                     — |                   501 |
| `desktop/src/pilot`, product-строки                             |                15 032 |                15 073 |
| `desktop/src/pilot`, product-файлов / исходных файлов           |               21 / 22 |               23 / 24 |
| Всего, product-строки                                           |               105 607 |               105 648 |
| Максимальный product-файл `desktop/src/pilot`                   | `app_wiring.rs` 2 701 | `app_wiring.rs` 2 701 |
| Максимальный product-файл всего                                 | `app_wiring.rs` 2 701 | `app_wiring.rs` 2 701 |

Числа — `python scripts/dedup_metrics.py`. `app_settings.rs` уменьшился на 680 product-строк:
691 перенесённая строка минус 11 строк новой шапки/реэкспортов; сумма `app_settings` (1 399),
`requests.rs` (220) и `pages.rs` (501) равна 2 120, то есть `desktop/src/pilot` вырос на 41
product-строку (220 + 501 − 680), всего — на 41. `desktop/src/pilot` теперь 23 product-файла и 24
исходных файла. Выше порога в 1 500 product-строк остаются `desktop/src/pilot/app_wiring.rs`
(2 701, общий максимум) и `models/src/device_state.rs` (2 093). Следующий кандидат по §Ф2 —
`desktop/src/pilot/app_wiring.rs` или `models/src/device_state.rs`; `app_settings.rs` — 1 399,
`app_library.rs` — 1 097.
