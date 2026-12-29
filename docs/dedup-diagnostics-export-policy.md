# P2. Независимая политика экспорта диагностики

**База:** `b908379b51e6a5de930a3a8d9981420698b3dd81` (`master`).
**Ветка:** `audit/a-diagnostics`, worktree `D:\OpenSCL4-wt\audit-a-diagnostics`,
`CARGO_TARGET_DIR=D:\OpenSCL4-target\audit-a-diagnostics`.
**Объём:** `core/crates/diagnostics/src/lib.rs`, новый
`core/crates/diagnostics/src/policy.rs`, новый
`core/crates/diagnostics/tests/export_policy.rs` и этот документ, плюс ссылки в
`docs/dedup-r4-identify.md` и ADR-0005. `core/crates/models` не изменялся; golden-кадры,
фикстуры, `core/data`, parity-матрица, UI, session и публичные сигнатуры не менялись.

## 1. Проблема

`diagnostics::state_identifiers` / `sanitized_frame` разрешали экспорт полного state-кадра
через `model.decode_confirmed_state(body)` плюс список из 25 моделей. Список защищал 15
metadata-only моделей, но границы допустимого формата внутри разрешённых 25 задавал сам
декодер: он проверял точную подтверждённую длину и серийник. Поэтому будущее расширение
`decode_confirmed_state` (новая длина, новый вариант того же формата) автоматически
расширило бы экспорт: такой кадр стал бы `CaptureOutcome::Sanitized`, а его байты попали бы
в `frames.jsonl` и `manifest.json` без отдельного review политики экспорта.

`state_identifiers` был единственным местом, где принималось решение «байты можно писать в
ZIP». Он одновременно знал и формат протокола, и разрешение на публикацию, причём второе
зависело от первого. Это смешение и есть предмет аудита.

## 2. Решение

В diagnostics добавлен приватный модуль `policy` с одной декларативной таблицей
`REVIEWED_STATE_LAYOUTS` и функцией `reviewed_state_masks(model, body)`.

- Строка таблицы — reviewed layout одной модели: `model`, **точные литеральные длины тела
  состояния** и дополнительные диапазоны масок. Таблица перечисляет ровно те 25 моделей,
  что и прежде; 15 metadata-only моделей в ней отсутствуют.
- `reviewed_state_masks` сначала находит строку модели, затем проверяет, что длина тела
  входит в её точные reviewed-длины, затем проверяет reviewed-вариант серийника и только
  после этого возвращает маски. Модель без строки, чужая длина, неизвестный хвост или
  серийник другой модели дают `None` — вызывающий `sanitized_frame` оставляет
  `CaptureOutcome::MetadataOnly` (fail closed).
- Смещение серийника по-прежнему берётся из проверенного факта раскладки
  `registry::state_serial_range`; дополнительные диапазоны (`D1301` `30..36`, `A3954`
  `38..44`) явно записаны в таблице. У `A3031` серийника в state нет, её маска пуста.
- Серийный вариант — часть reviewed-строки, а не решение декодера: для моделей с
  серийником в state он должен быть 16 ASCII-алфавитно-цифровых байт с префиксом публичного
  кода (или его числовой части); `A3954` дополнительно допускает нулевую заглушку
  опубликованного захвата; `D1202`/`D1202C` делят семейный префикс `1202`; `A3031`
  серийника в state не имеет.
- После политики `state_identifiers` всё ещё вызывает `model.decode_confirmed_state(body)?`.
  Декодер остаётся проверкой полей и серийника и может сузить экспорт (испорченные поля,
  неподходящая раскладка при той же длине), но не расширить его: разрешение на запись
  байтов уже дано или не дано независимой reviewed-таблицей.

Поток решения для state-кадра (`01 01`, `Direction::Inbound`):

```text
sanitized_frame → state_identifiers
  → policy::reviewed_state_masks(model, body)   // модель + точная длина + серийный вариант
      None → MetadataOnly, байтов нет
      Some(masks) → model.decode_confirmed_state(body)? // только проверка полей
          None → MetadataOnly
          Some → замаскировать masks → encode_frame_with(framing, …)
```

`WireTap::record_frame` и `ProbeResult::from_reply` по-прежнему идут через один и тот же
`sanitized_frame`, поэтому отдельной политики в UI, `SessionRunner` или `session` нет.
Зависимость остаётся `diagnostics → models`; цикла `models ↔ diagnostics` нет. Модуль
`policy` приватный, публичные API `openscl4-diagnostics` не изменились, `#![forbid(unsafe_code)]`
сохранён.

### Reviewed-таблица

| Модель | Длины тела | Маскируемые байты |
| ------ | ---------- | ----------------- |
| A3004  | 61         | 7..23             |
| A3005  | 55         | 7..23             |
| A3027  | 61, 62     | 44..60            |
| A3030  | 61, 62     | 44..60            |
| A3031  | 44         | —                 |
| A3033  | 34         | 17..33            |
| A3062  | 95         | 7..23             |
| A3116  | 36         | 10..26            |
| A3330  | 70         | 14..30            |
| A3388  | 66         | 14..30            |
| A3876  | 94         | 14..30            |
| D1101  | 69         | 14..30            |
| A3944  | 88         | 16..32            |
| A3945  | 72         | 16..32            |
| A3947  | 159        | 16..32            |
| A3948  | 88         | 16..32            |
| A3949  | 88         | 16..32            |
| A3953  | 158        | 16..32            |
| A3954  | 165        | 16..32, 38..44    |
| A3955  | 155        | 16..32            |
| A3957  | 154        | 16..32            |
| A3959  | 91         | 16..32            |
| D1202  | 152        | 16..32            |
| D1202C | 152        | 16..32            |
| D1301  | 150        | 14..36            |

Длины и маски — литералы политики; они не импортируются из `STATE_LENGTH` драйверов.
Смещения серийников совпадают с `registry::state_serial_range` на базе; это проверено
тестами для всех 25 моделей.

## 3. Границы и сохранённые инварианты

- Metadata-only список не изменился: `A3028`, `A3029`, `A3035`, `A3040`, `A3909`, `A3926`,
  `A3930`, `A3931`, `A3933`, `A3935`, `A3936`, `A3939`, `A3951`, `A3952`, `A3968` остаются
  без bytes даже тогда, когда `decode_confirmed_state` успешно разбирает их состояние
  (`decoded_states_without_a_reviewed_export_layout_stay_metadata_only`).
- Discovery, confirmed и reviewed-export — разные вещи и не заменяют друг друга.
  `registry::identify_state` по-прежнему шире экспорта (`A3949` от 88 байт без верхней
  границы, `A3062` через общий `A3035`-серийник от 95 байт, dual-battery без верхней
  проверки). `decode_confirmed_state` проверяет точный подтверждённый layout, но разрешение
  на экспорт даёт только строка политики. `A3949` 89/120, `A3062` 96 и A3951-подобный
  88-байтовый кадр с серийником `A3949` остаются metadata-only.
- Неоднозначные длины не выбирают чужую reviewed-строку: 61 байт у `A3004`/`A3027`/`A3030`
  различается серийным вариантом; 88 байт у `A3944`/`A3948`/`A3949` — так же. Общий
  семейный layout `D1202`/`D1202C` (152 байта, серийник `1202…`) разрешён обоим публичным
  кодам, потому что подтверждённый код выбирается метаданными сервиса; это сохранённое
  поведение, а не конфликт.
- `A3027`/`A3030` экспортируют оба reviewed-варианта — 61 и 62 байта (необязательный
  touch-флаг). `A3031` экспортирует 44 байта без маски в state; её серийник маскируется в
  identity (`10..26`). `D1301` маскирует `14..36` (серийник и следующие 6 байт); `A3954` —
  `16..32` и `38..44` (серийник устройства и кейса).
- Если модель распознана по ответу identity `01 05`, экспорт маскирует байты тела `10..26`.
  Это правило действует и до подтверждения модели. Если распознать модель не удалось
  или она отличается от ранее подтверждённой, в экспорт попадают только метаданные.
- `Battery`/`Charging` сохраняют только короткие reviewed-длины. Исходящие `0b 81..83`
  с шестью байтами обнуляются. Для страницы peer-list `0b 01` сохраняются только метаданные.
  Пустые разрешённые тела и A3954 sound-mode write
  обрабатываются как раньше. Порядок проб `State → Battery → Charging` и их таймауты не
  менялись.
- Маски применяются до кодирования кадра, поэтому их не содержат ни `frame_bytes`, ни
  `response_hex`, ни `frames.jsonl`/`manifest.json`/ZIP, ни `Debug`-представления
  `WireTap`/сессии/пробы. Тест `reviewed_exports_contain_no_identifiers_in_archive_manifest_frames_debug_or_hex`
  проходит по всем 25 reviewed-моделям с синтетическими маркерами в серийниках и
  дополнительных диапазонах.

### Остаточная граница гарантии

Политика независимо фиксирует модель, точные длины, серийный вариант и маски. Если
декодер в будущем начнёт принимать **другую раскладку той же длины с тем же серийным
префиксом**, политика не отличит её без отдельного признака варианта; сейчас таких
подтверждённых раскладок в наборе нет, а A3951-подобный кадр той же длины отвергается
проверкой полей. Новый размер, новая модель или новый серийный вариант экспорт не
расширяют: нужна явная строка/ветка в `policy.rs` и ревью. Семантическое расширение
допустимых значений полей в уже reviewed layout не меняет разрешённый набор байтов и
масок, но остаётся изменением декодера, которое следует сопровождать проверкой этой
политики.

## 4. TDD: red → green и мутация декодера

Первый тест —
`core/crates/diagnostics/tests/export_policy.rs::a_decoder_accepted_length_outside_the_reviewed_policy_stays_metadata_only`.
Он берёт подтверждённое состояние `A3944` (88 байт), добавляет один байт (89) и требует
`MetadataOnly`/`Unexpected` от `WireTap` и `ProbeResult` без байтов.

На нетронутой базе декодер сам отвергает 89 байт, поэтому красный тест был получен
**контролируемой временной мутацией декодера**, без выдуманной production-поддержки:
в `core/crates/models/src/a3944.rs` `has_confirmed_layout` временно стал принимать
`STATE_LENGTH | STATE_LENGTH + 1`. Результат до реализации политики:

```text
test tests::a_decoder_accepted_length_outside_the_reviewed_policy_stays_metadata_only ... FAILED
assertion `left == right` failed
  left: Sanitized
 right: MetadataOnly
```

То есть расширение декодера действительно само открывало запись байтов в экспорт. Затем
добавлены `policy.rs` и вызов `reviewed_state_masks` в `state_identifiers`; с той же
мутацией тест позеленел (`MetadataOnly`), а после возврата `has_confirmed_layout` к
исходному виду `git diff -- core/crates/models` пуст. Мутация в коммит не входит.
Дополнительно граница политики проверяется юнит-тестами `policy.rs`, которые вызывают
`reviewed_state_masks` напрямую: 88/87/89 и 20 байт, серийник другой модели, неалфавитный и
слишком короткий серийник, нулевая заглушка `A3954`, семейный серийник `D1202`, модель без
reviewed-строки. Публичный путь для нулевой заглушки A3954 (`Sanitized`) и конфликта
модели/серийника (`MetadataOnly`) проверяет
`serial_variants_and_model_conflicts_are_reviewed` в `export_policy.rs`.

## 5. Тесты и покрытие

Новый файл `export_policy.rs` добавляет 10 интеграционных тестов; в `policy.rs` — 4
юнит-теста. Все прежние тесты диагностики (`identification_export.rs` — 6, `probes.rs` —
15, `wire_tap.rs` — 19, `export_zip.rs` — 3) оставлены без изменений и проходят.

| Требование аудита                                                                         | Где проверено                                                                                                                                               |
| ----------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Все 25 разрешённых моделей экспортируются, маски точны                                    | `all_twenty_five_reviewed_models_keep_reviewed_bytes_and_masks`                                                                                             |
| Все 15 metadata-only моделей остаются без байтов, хотя декодируются                       | `decoded_states_without_a_reviewed_export_layout_stay_metadata_only`                                                                                        |
| Увеличенная/уменьшенная длина, неизвестный хвост, конфликт модели и серийника             | `changed_lengths_tails_and_serial_conflicts_stay_metadata_only`                                                                                             |
| Discovery и альтернативный формат не дают разрешения                                      | `discovery_and_alternative_formats_do_not_grant_export_permission`                                                                                          |
| Неоднозначные длины 61/88 и семейство D1202/D1202C                                        | `ambiguous_lengths_do_not_select_another_models_reviewed_layout`                                                                                            |
| A3954 device+case serial, D1301 serial+6 байт                                             | `a3954_and_d1301_extra_identifier_ranges_are_masked_before_any_encoding`, `reviewed_exports_contain_no_identifiers_in_archive_manifest_frames_debug_or_hex` |
| A3027/A3030 вариант 62 байта                                                              | `the_optional_sixty_two_byte_variant_is_reviewed_for_a3027_and_a3030`                                                                                       |
| Нет идентификаторов в ZIP/`frames.jsonl`/`manifest.json`/Debug/hex (raw, compact, spaced) | `reviewed_exports_contain_no_identifiers_in_archive_manifest_frames_debug_or_hex`                                                                           |
| Серийные варианты: чужая модель, неалфавитный/короткий серийник, заглушка A3954, конфликт | `serial_variants_and_model_conflicts_are_reviewed`, `policy_rejects_non_alphanumeric_short_and_foreign_serials`                                             |
| Независимость от decoder: граница политики                                                | 4 юнит-теста в `core/crates/diagnostics/src/policy.rs`; red→green мутация §4                                                                                |
| identity/battery/charging/peer/outbound MAC, порядок проб                                 | прежние `identification_export.rs`, `wire_tap.rs`, `probes.rs`, `export_zip.rs` без изменений                                                               |

`git diff --stat` на базе: изменён только `core/crates/diagnostics/src/lib.rs` (вызов
политики вместо локальной таблицы), добавлены `policy.rs`, `export_policy.rs` и этот
документ. Golden-кадры, `core/data`, `Cargo.lock`, `docs/model-parity-surfaces.json` и
`docs/dedup-baseline.md` не редактировались.

## 6. Гейт

| Команда                                                                                                                                        | Результат                                                           |
| ---------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------- |
| `cargo fmt --all --check`                                                                                                                      | OK                                                                  |
| `cargo test --locked -p openscl4-models -p openscl4-session -p openscl4-transport-mock`                                                        | OK: 65 целей, 1 477 passed, 0 failed                                |
| `cargo test --locked -p openscl4-models --no-default-features`                                                                                 | OK: 23 цели, 622 passed, 0 failed                                   |
| `cargo test --locked -p openscl4-protocol --test conformance`                                                                                  | OK: 1 passed, 0 failed                                              |
| `cargo test --locked -p openscl4-diagnostics`                                                                                                  | OK: 7 целей, 57 passed (43 прежних + 14 новых), 0 failed            |
| `cargo clippy --locked -p openscl4-models -p openscl4-session -p openscl4-diagnostics -p openscl4-transport-mock --all-targets -- -D warnings` | OK, предупреждений 0                                                |
| `cargo test --locked -p openscq30-lib -p openscq30-desktop`                                                                                    | OK: 12 целей, 893 passed, 2 ignored, 0 failed                       |
| `cargo check --locked --workspace --all-targets`                                                                                               | OK                                                                  |
| `python -m unittest discover -s scripts/tests -q`                                                                                              | OK: 113 тестов                                                      |
| `python scripts/model_parity_surfaces.py --check`                                                                                              | green (3403/3403 = 100 %, 3231 verified, 172 exception, blocking 0) |
| `python scripts/dedup_metrics.py --over 1500`                                                                                                  | product-строк 104 282; файлов свыше 1 500 строк нет                 |
| `cargo build --locked -p openscq30-desktop --bin openscl4`                                                                                     | OK                                                                  |

Дополнительно изменённые документы проверены `prettier@3.9.10 --check` (OK). Гейт
запускался с `CARGO_TARGET_DIR=D:\OpenSCL4-target\audit-a-diagnostics`; логи шагов —
`D:\OpenSCL4-target\audit-a-diagnostics\audit-a-logs\*.log`. Непройденных проверок нет;
UIA агентом A не запускалась.

## 7. Метрики

`python scripts/dedup_metrics.py --over 1500`, база `b908379b5` → ветка:

| Показатель                        |           База |          После |            Δ |
| --------------------------------- | -------------: | -------------: | -----------: |
| product-строк всего               |        104 093 |        104 282 |         +189 |
| product-строк `core/crates`       |         30 220 |         30 409 |         +189 |
| physical-строк всего              |        208 716 |        209 965 |       +1 249 |
| source / product / test файлов    | 716 / 641 / 75 | 718 / 642 / 76 | +2 / +1 / +1 |
| product-файлов больше 1 500 строк |              0 |              0 |            0 |

Прирост product-строк +189: `policy.rs` — 228 product-строк (354 physical, в том числе
встроенный тестовый блок), `lib.rs` — −39 (8 добавлено, 47 удалено). Встроенные тесты и
`tests/export_policy.rs`, а также документ не входят в product-метрику. Максимальный
product-файл остался `session/src/machine_impl.rs` (1 467).

Паритет: `python scripts/model_parity_surfaces.py --check` — green на базе и после;
`--report` — `3403/3403 = 100.0%` (3231 verified, 172 exception), blocking rows 0.
Python-набор — 113 тестов.

## 8. Риски и интеграция с B

- Поведение для всех существующих валидных кадров сохранено; меняется только источник
  разрешения (теперь явная reviewed-таблица) и добавляется независимая проверка серийного
  варианта. Прежние 43 теста диагностики и 13 тестов R4a/R4b остаются зелёными.
- Остаточный риск из §3: новая раскладка той же длины и с тем же серийным префиксом должна
  получить явный reviewed-вариант; сейчас таких подтверждённых форматов нет.
- Для интеграции с B достаточно взять коммит `audit/a-diagnostics` как есть: ветка не
  меняет UI, `desktop`, `session`, публичные API и локальный план (его обновляет C).
  Пересечение с работой B возможно только в документации; файлы
  `core/crates/diagnostics/src/policy.rs`, `tests/export_policy.rs` и
  `docs/dedup-diagnostics-export-policy.md` новые, а `lib.rs` меняет только
  `state_identifiers`. После объединения с B нужно повторить
  `cargo test --locked -p openscl4-diagnostics` (и UIA-сценарий диагностики, если B
  меняет страницу), чтобы убедиться, что UI-путь по-прежнему получает `Sanitized` только
  для reviewed-форм.
