# #431 — Android A6: capability-scoped privacy exception, честные gap и shared/Desktop consistency

> [Итоговая виртуальная приёмка #431](431-android-a6-acceptance.md) — 40 кодов, 194/194 строк подтверждены. Числа предыдущих раундов ниже сохранены для истории.

Тикет: [#431](https://github.com/SckraT/OpenSCL4/issues/431), часть
[#420](https://github.com/SckraT/OpenSCL4/issues/420), волна
[#261](https://github.com/SckraT/OpenSCL4/issues/261), условия
[#143](https://github.com/SckraT/OpenSCL4/issues/143#issuecomment-7135073153).
Этот отчёт — самопроверка после третьего раунда ревью и исправлений Codex
(четвёртый раунд) PR #464; независимое
ревью организует координатор отдельно. **PR остаётся draft и не готов к merge**:
строгий A6 gate намеренно красный из-за gap, требующих отдельного решения
владельца или независимого подтверждения.

- Worktree: `D:\OpenSCL4-wt\android-431-parity`, ветка `codex/android-431-parity`.
- Draft PR: [#464](https://github.com/SckraT/OpenSCL4/pull/464), база
  `integration/android-431-base`, BASE SHA `2795e0aa0d5bf9475e95fb12ef33cdba9ac14920`.
- Проверенная ревизия — HEAD ветки после четвёртого раунда; окончательный SHA —
  в PR/Checks #464. `master` не менялся; default backend, legacy,
  applicationId, versionCode и подпись не менялись. Телефон и #276 не запускались.

## Итог A6 после третьего ревью (честный, не accepted)

| Показатель                                      | Значение                                                                      |
| ----------------------------------------------- | ----------------------------------------------------------------------------- |
| Модельных кодов                                 | 40                                                                            |
| Строк матрицы всего                             | 194 = 160 модельных + 34 прикладные                                           |
| `verified`                                      | **167** = 99 read-строк + 34 write-строки + 34 прикладные                     |
| `gap`                                           | **27** = 21 read-строка семи моделей + 6 write-строк                          |
| row-level `exception`                           | **0** (AEXC-002…005 удалены)                                                  |
| capability-level exceptions                     | **123** записи AEXC-001 = 120 serialNumber + 3 caseSerialNumber (read-строки) |
| `ownerDecisions`                                | **1**: OD-001 (#138 privacy)                                                  |
| `capabilityGaps`                                | **82**: **63 resolved**, **19 gap** (0 open-claimed)                          |
| `model_parity_android.py --check` (A0)          | PASS (advisory; 46 blocking remain for A6)                                    |
| `model_parity_android.py --check --strict` (A6) | **FAIL/exit 1** — 46 blocking = **27 row(s), 19 open capabilityGap(s)**       |
| `model_parity_surfaces.py --check`              | PASS; знаменатель **3403/3403**, Desktop/CLI не сломан                        |

### Требуемые отдельные Android owner decisions (owner 2026-12-16 отклонил исключения)

Владелец 2026-12-16 по пяти техническим группам ответил «Не утверждаю — оставить
gap». GitHub comment anchor не дан, поэтому это **не** записано как
owner decision / OD-ID; указанные строки и capabilityGaps несут `status: gap`,
`ticket: #431`, причину «требуется отдельное решение владельца или независимое
подтверждение». `OD-002` (#372) и `AEXC-002…AEXC-005` полностью удалены и для
Android не используются.

| Модель    | Gap capability (count)                                                                                              | Gap rows                                                                                         | Почему нужен sign-off / минимальный scope                                                                                                                                                                                                                   |
| --------- | ------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| A3931     | `leftDoublePress`, `leftLongPress`, `leftSinglePress`, `rightDoublePress`, `rightLongPress`, `rightSinglePress` (6) | все 4 операции (read-settings, read-settings-notification, read-settings-widget, write-settings) | В захваченном состоянии все кнопки disabled; capture с включёнными кнопками отсутствует, legacy default-enabled не доказательство. Нужен Android owner decision на эти 6 capabilities × 4 строки или новый capture/реализация с независимым подтверждением. |
| A3935     | те же 6 gesture capabilities                                                                                        | все 4 операции                                                                                   | То же ограничение capture, отдельная модель. Минимальный scope — 6 capabilities × 4 строки A3935.                                                                                                                                                           |
| A3028     | `autoPowerOff` (1)                                                                                                  | все 4 операции                                                                                   | 60-byte состояние без ExtraFields; 67-byte core test документирует только A3028, а Android synthetic responder не считается независимым подтверждением. Нужно owner decision или независимый 67-byte capture/подтверждённый state.                          |
| A3029     | `autoPowerOff` (1)                                                                                                  | все 4 операции                                                                                   | 60-byte состояние без ExtraFields; 67-byte capture для A3029 отсутствует. Нужен owner decision или независимое подтверждение.                                                                                                                               |
| A3951     | `noiseCancelingMode`, `transparencyMode`, `customNoiseCanceling` (3)                                                | все 4 операции                                                                                   | Сессионной команды выбора sub-mode нет в существующем shared/session contract; legacy echo не подтверждает запись. Нужен owner decision на 3 capability × 4 строки или реальная команда с независимым подтверждением.                                       |
| A3955     | `immersiveExperience` (1)                                                                                           | все 4 операции                                                                                   | Запись acknowledgement-only, читаемого поля в state нет; нельзя выдавать ACK за подтверждённое значение. Нужен owner decision или подтверждённый readback.                                                                                                  |
| A3909     | `batteryLevelLeft` (1)                                                                                              | только 3 read-строки (write-settings не содержит information)                                    | Захваченное состояние содержит отсутствующий левый уровень `0xFF`; значения нет. Нужен owner decision на read-only capability или capture с левой батареей.                                                                                                 |
| **Итого** | **19 capabilityGaps**                                                                                               | **27 строк** (6 моделей × 4 =24 write+read + A3909 3 read; A3909 write остаётся verified)        | 19 open capabilityGaps + 27 row gaps = **46 blocking A6 strict**.                                                                                                                                                                                           |

## Что исправлено в третьем раунде

### 1. Owner decisions: OD-002/AEXC-002..005 удалены; 19 gap + 6 write-строк — gap

- В `docs/model-parity-android.json` удалены `ownerDecisions.OD-002`,
  `AEXC-002…AEXC-005`; в `docs/model-parity-android-exceptions.md` остался только
  `AEXC-001`. Владелец не давал GitHub anchor для решения 2026-12-16, поэтому
  оно не оформлено как OD/exception, а зафиксировано причиной gap.
- 19 capabilityGaps пяти групп имеют `status: gap`, `ticket: #431`, причину без
  evidence (гейт запрещает evidence на gap capabilityGap). 27 строк (21 read +
  6 write) имеют `status: gap`, `gap: {ticket: "#431", reason: ...}`, без
  evidence. Остальные строки этих моделей не заявляют acceptance за gap
  capabilities.
- A3028/A3029 `autoPowerOff`, A3951 sub-modes, A3955 `immersiveExperience`,
  A3931/A3935 gestures и A3909 `batteryLevelLeft` **не** переведены в verified
  попыткой/синтетическим ответом: владелец явно сказал оставить gap.

### 2. Capability-scoped AEXC-001 (вместо 120 whole-row исключений)

- Новая схема строки: необязательное `capabilityExceptions: {capability: "AEXC-NNN"}`
  на `verified` или `gap` строке. Гейт проверяет:
    - ключ входит в `capabilities` строки;
    - строка не `exception`/`unknown` и не сочетается с row-level `exception`;
    - exception объявлен, его `models`, `capabilities`, `operations` и `call_sites`
      покрывают каждую объявленную capability и строку;
    - на `verified` строке сохраняется требование `evidence` с `test:`/`run:` для
      остальных, не-исключённых capabilities строки.
- `AEXC-001` сужен до `capabilities: serialNumber, caseSerialNumber`; единственный
  `ownerDecision` — `OD-001` (#138, https://github.com/SckraT/OpenSCL4/issues/138#issuecomment-7133949820).
  Он покрывает 123 capability-записи (120 serialNumber + 3 caseSerialNumber на
  read-строках A3954), а не заряд/прошивку/EQ/режим.
- `scripts/model_parity_android.py`: `ROW_FIELDS`/`APPLICATION_ROW_FIELDS`,
  `_check_row_common`, `_check_exception_usage`, report (`capabilityExceptions`,
  `capabilityExceptionsUsed`); row-level `exception` schema остаётся для будущего,
  но в матрице не используется.
- Python negative-мутации: 11 новых тестов на capability-scope (чужая capability,
  capability вне строки, неизвестный id, unknown-строка, сочетание с row-level
  exception, отсутствие test evidence, application-row, drift scope по
  capability/operation/call site, owner-rejected gap нельзя выдать за
  capability exception). `ValidDocumentTest` проверяет точные числа 167/27/0,
  123 capability-записи, 82/63/19 capabilityGaps, 46 blocking.

### 3. A3909 `presetEqualizerProfile = None` restore

- `catalog::command` для `presetEqualizerProfile` принимает `optionalString null`:
  как legacy handler, выбирает custom preset с текущей кривой
  (`custom_curve(state, current_visible_curve)`) через `ApplyQuickPreset`.
- `equalizer_write_is_ack_only` для A3909: custom-кривая с ненулевыми gains
  остаётся ACK-only (`Accepted`), а нулевая custom-кривая может быть подтверждена
  свежим состоянием (`Applied`), потому что A3909 state возвращает custom preset
  id + нулевую кривую. Это позволяет восстановить исходный `None` честным
  `Applied`.
- `parity_tests.rs` всегда отправляет null для исходного `None` (не пропускает
  restore под `if initial_preset_value.is_some()`), проверяет `Applied` и точное
  равенство `presetEqualizerProfile` исходному значению; тест
  `a3909_connected_pair_confirms_a_factory_preset_and_acknowledges_the_custom_curve`
  проходит. Ненулевая ACK-only кривая по-прежнему покрыта существующим тестом.

### 4. A3954 `windNoiseDetected` — сохранение значения до/после

`a3954_restored_airplane_and_wind_controls_are_confirmed_and_reversible` теперь
снимает `information_value(windNoiseDetected)` до записей и сверяет его после
записи windNoiseSuppression (свежий snapshot), после восстановления wind, после
записи airplaneMode и после восстановления airplaneMode (snapshot и view).
Только наличие типа больше не считается доказательством.

### 5. Shared/Desktop consistency после восстановления A3954/D1202

- A3954 `airplaneMode`/`windNoiseSuppression`/`windNoiseDetected` и D1202/D1202C
  `windNoiseDetected` — это реальные shared-изменения из второго раунда
  (`driver.rs`/`sound_values.rs` + `catalog.rs`/`helpers.rs`), поэтому
  `docs/model-parity-surfaces.json` обновлена: 5 capabilities × поверхности
  `desktop-pilot` + `cli` (10 клеток) переведены из `exception` в `verified` с
  Desktop (`app_settings.rs`) и CLI (`wave3_controls.rs`) тестами.
  `docs/model-parity-exceptions.md`: удалены устаревшие `EXC-005` и `EXC-012`;
  знаменатель остался **3403/3403**, `model_parity_surfaces.py --check` зелёный.
- Desktop tests расширены: A3954 airplane/wind rows на device page, A3954 и
  D1202/D1202C `windNoiseDetected` information на About-странице; CLI test
  добавляет A3954 airplane/wind/detection read+write+restore и D1202/D1202C
  wind detection info. `docs/development.md` и текущие docs больше не утверждают,
  что airplane/wind/detection отсутствуют; исторические fill-документы не
  являются действующей матрицей.
- Shared matrix изменена только ради истинности shared-полей, не для
  Android-гейта; A3954 restorations были приняты во втором раунде.

### 6. Сохранённые исправления второго раунда (не откатывались)

- Два слота уведомления всегда (`[null,null]` при пустом Room), `refresh()` после
  изменения слота, тест `modularSlotConfigurationReadsAndWritesTheLegacyModelKeyedRoomRows`.
- Per-model поверхности: `android-parity-snapshots.json` (40 реальных каталогов),
  `ModularParitySurfacesTest` и Robolectric
  `all_forty_confirmed_model_catalogs_build_their_own_device_notification`;
  evidence 80 notification/widget строк обновлён.
- Round-trip 39 моделей по явной карте, без silent retry; A3116 local profile;
  A3909 ACK-only и пустой `AEXC-005` больше не используются.
- A3876 `Lights` (wire id 14) и UI слотов остаются найденными parity-дефектами в
  scope PR; `A3876` проверяется widget projection и общим каталогом.

## Команды и результаты (после третьего раунда)

Все команды — из корня worktree; Gradle — из `android/` с
`D:\Projects\OpenSCL4-toolchains\env.ps1`.

| Команда                                                                                                     | Результат                                                                          |
| ----------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------- |
| `cargo fmt --all -- --check`                                                                                | PASS                                                                               |
| `cargo test --locked -p openscq30-android -p openscl4-profiles`                                             | PASS: **165 + 7**, 0 failed                                                        |
| `cargo test --locked -p openscl4-models -p openscl4-session -p openscl4-transport-mock`                     | PASS: **1477**, 0 failed                                                           |
| `cargo test --locked -p openscl4-diagnostics`                                                               | PASS: **57**, 0 failed                                                             |
| `cargo test --locked -p openscl4-protocol --test conformance`                                               | PASS: **1/1** (503 кадра)                                                          |
| `cargo test --locked -p openscq30-lib`                                                                      | PASS: **435**, 0 failed                                                            |
| `cargo test --locked -p openscq30-cli` (lib + все integration-тесты)                                        | PASS: **265** (79 lib + 63 device + 121 pilot + 2 новых), 0 failed                 |
| `cargo test --locked -p openscq30-desktop`                                                                  | PASS: **478** (447 lib + 31 integration), 0 failed                                 |
| `cargo clippy --locked -p openscq30-android -p openscq30-lib -p openscq30-cli --all-targets -- -D warnings` | PASS                                                                               |
| `python -m unittest scripts.tests.test_model_parity_android`                                                | PASS: **103** теста                                                                |
| `python -m unittest discover -s scripts/tests`                                                              | PASS: **234** теста (включая capability-scope mutations)                           |
| `python scripts/model_parity_android.py --check`                                                            | **PASS A0**: 46 blocking remain for A6 (27 row gap, 19 open capabilityGap)         |
| `python scripts/model_parity_android.py --check --strict`                                                   | **EXPECTED FAIL exit 1**: 46 blocking = 27 row(s), 19 open capabilityGap(s)        |
| `python scripts/model_parity_surfaces.py --check`                                                           | PASS green, denominator **3403/3403**                                              |
| `ktlint --editorconfig=.editorconfig -F` (изменённые Kotlin второго раунда)                                 | PASS (round-2 Android code unchanged in round 3)                                   |
| `:app:generate-uniffi-bindings-debug-x86_64`, `:app:compileX86_64DebugAndroidTestKotlin`, assemble          | PASS on final tree (round-3 Gradle log)                                            |
| JVM `:app:testX86_64DebugUnitTest` / Robolectric                                                            | PASS on final tree: **624** / **9**                                                |
| AVD `Pixel_8_Pro` connected suite                                                                           | **67/67** (round-2; UI/app code unchanged in round 3, not rerun; emulator stopped) |

Команды Rust/CLI/desktop выполнены полностью в этой ревизии; подробные логи —
`D:\OpenSCL4-target\android-431-parity\round3-*.log` и `round2-*.log`.
Строгий A6 не заявляется зелёным; его 46 blockers перечислены выше.

## Четвёртый раунд: замечания Codex S2/S3/S4

Независимое ревью Codex указало на четыре P2-проблемы. Они исправлены без
изменения scope и без ослабления gate; owner-решение не менялось, strict
по-прежнему **exit 1 с 46 blockers** (27 row gap + 19 open capabilityGap),
`verified` 167, `gap` 27, capability-level AEXC-001 123, ownerDecisions только
OD-001 (#138).

1. **S2 — airplaneMode mismatch после отправленного кадра.**
   `WriteTarget::AirplaneMode` в `core/crates/session/src/machine.rs` больше не
   возвращает `Model(InvalidSoundModeWrite)` → `Rejected { UnsupportedSoundMode }`.
   Добавлен типизированный
   `CommandError::AirplaneModeMismatch { requested, observed }`; Android-мост
   (`From<CommandError>` в `android/src/modular/types.rs`) относит его к
   `ModularCommandFailure::Unconfirmed`, поэтому `write_setting` возвращает
   `Failed { failure: Unconfirmed }`, а не pre-write `Rejected`. Последний
   подтверждённый снимок сохраняется со старым airplane byte.
    - SessionHandle-регрессия:
      `core/crates/session/tests/a3954_parity.rs::an_airplane_mode_read_back_mismatch_is_typed_and_keeps_the_confirmed_controls`
      — фиксирует отправленный 4-байтный кадр `[00 0b 01 01]`, typed mismatch
      `{ requested: true, observed: Some(false) }`, сохранённые соседние контролы,
      повторную подтверждённую запись после одноразового mock-сценария.
    - Отказ до кадра отдельно:
      `an_airplane_mode_write_on_an_unwritable_measured_state_is_rejected_before_a_frame`
      — `RejectedBeforeWrite(InvalidSoundModeWrite)` и ноль кадров.
    - Регрессия Rust-моста через прямой вызов `ModularSessionService::write_setting`.
      Этот тест не вызывает сгенерированные Kotlin-биндинги.
      `android/src/modular/catalog_tests.rs::a3954_airplane_mode_mismatch_is_unconfirmed_and_keeps_the_confirmed_controls`
      — `Failed { failure: Unconfirmed }`, зафиксированный кадр, сохранение
      last-confirmed и повторный `Applied`; отдельно
      `airplane_mode_refusals_before_a_frame_stay_distinct_from_unconfirmed_writes`
      — pre-write `Rejected` без кадра и top-level `UnsupportedSetting`.
2. **S3 — полное 4-байтное тело обеих записей A3954.**
   `android/src/modular/parity_tests.rs::a3954_restored_airplane_and_wind_controls_are_confirmed_and_reversible`
   теперь использует фиксированное состояние
   `with_a3954_sound_mode_controls([0x00, 0x08, 0x01, 0x03])` (NoiseCanceling,
   position 8, AutomaticUpdate, wind suppression + detection) и независимые
   литеральные golden-тела: `[00 08 01 00]` (wind write), `[00 08 01 01]`
   (wind restore), `[00 08 00 01]` (airplane write), `[00 08 01 01]`
   (airplane restore). Новый
   `a3954_four_byte_golden_detects_every_neighbour_and_expected_body_mutation`
   проверяет допустимые варианты соседних полей. Для Normal используется
   позиция 6. Каждый вариант требует `Applied` и ровно один кадр с ожидаемыми
   четырьмя байтами. Для цикла записи и возврата ответы `01 01` воспроизводятся
   из `a3954-pilot-state.bin` с фиксированной последовательностью состояний
   независимо от содержимого исходящей команды.
3. **S4 — `test:`-ссылки: только реальные определения тестов.**
   `scripts/model_parity_android.py` получил `_resolve_test` и разборщики
   Rust/Kotlin/Python: исходник подходящего языка и тестовой зоны; точное имя
   `#[test]`/`#[tokio::test]` Rust-функции, `@Test`-функции Kotlin (включая
   backtick), Python `def test_*`/`Class.test_*`. Документ, пустое имя,
   комментарий, обычная функция, часть имени, переименованный тест,
   неверный язык/путь отклоняются. `source:`/`doc:`/`fixture:` сохраняют
   прежнее правило anchor-подстроки, `run:` — отдельное правило PASS/FAIL-лога.
   Ошибка `test:` — структурная (`validate()` непуст, exit 2) и диагностируется
   независимо от 46 gap-блокеров; capability/registry exceptions её не
   прикрывают. Все 88 действительных `test:`-ссылок матрицы (включая 6 новых
   A3954-тестов) разрешаются.
    - Новые тесты:
      `scripts/tests/test_model_parity_android.py::TestEvidenceReferenceTest`
      (document/empty/comment/helper/partial/renamed; Rust/Kotlin/Python
      определения; все действительные ссылки матрицы; strict-copy с gap-блоками
      и битой ссылкой).
    - В `.github/workflows/test-android.yml` шаги Python/Rust/503/Gradle после
      strict-gate получили `if: ${{ !cancelled() }}`, чтобы negative-тесты и
      ссылочные проверки реально исполнялись в CI, даже когда gate честно
      блокируется на owner-rejected gaps. Сам strict-gate не ослаблен и
      по-прежнему возвращает exit 1; reference error — отдельный exit 2.

### Результаты после четвёртого раунда

| Команда                                                                                                                                            | Результат                                                               |
| -------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------- |
| `cargo fmt --all --check`                                                                                                                          | PASS                                                                    |
| `cargo test --locked -p openscq30-android -p openscl4-profiles`                                                                                    | PASS: **168 + 7**, 0 failed                                             |
| `cargo test --locked -p openscl4-models -p openscl4-session -p openscl4-transport-mock`                                                            | PASS, 0 failed (включая new SessionHandle-регрессию)                    |
| `cargo test --locked -p openscl4-session --test a3954_parity`                                                                                      | PASS: **66**, 0 failed                                                  |
| `cargo test --locked -p openscl4-diagnostics`                                                                                                      | PASS: **57**, 0 failed                                                  |
| `cargo test --locked -p openscl4-protocol --test conformance`                                                                                      | PASS: **1/1** (503 кадра)                                               |
| `cargo test --locked -p openscq30-lib -p openscq30-cli`                                                                                            | PASS, 0 failed                                                          |
| `cargo clippy --locked -p openscq30-android -p openscq30-lib -p openscq30-cli -p openscl4-session -p openscl4-models --all-targets -- -D warnings` | PASS                                                                    |
| `python -m unittest scripts.tests.test_model_parity_android`                                                                                       | PASS: **110** (включая 7 новых evidence-reference тестов)               |
| `python -m unittest discover -s scripts/tests`                                                                                                     | PASS: **241**                                                           |
| `python scripts/model_parity_android.py --check --strict`                                                                                          | **EXPECTED FAIL exit 1**: 46 blockers (27 rows + 19 open capabilityGap) |
| `python scripts/model_parity_surfaces.py --check`                                                                                                  | PASS green, **3403/3403**                                               |

Примечание: новые изменения не меняют Kotlin UI и не меняют UniFFI-сигнатуры;
последний полный Android instrumentation прогон (67/67) и JVM/Robolectric
(624/9) относятся к предыдущему коду UI и здесь не переисполнялись. CI на
новом SHA должен подтвердить Rust/Python/bindgen/Gradle/сборку.

## Ограничения и блокеры

- **A6 не принят**: `--check --strict` exit 1, 46 blocking (27 row gaps + 19 open
  capabilityGaps); PR #464 остаётся draft. Нужны отдельные Android owner
  decisions или независимое подтверждение/реализация перечисленных 19
  capabilities / 27 строк. Решение владельца 2026-12-16 — отказ в Android
  исключениях для пяти групп, не approval.
- **Аппаратная приёмка #276** не выполнялась: телефон, реальный RFCOMM/ACL,
  30-секундное восстановление, системные нажатия и подписанное обновление 1.x —
  вне #431.
- **Виртуальность:** 40 кодов проверены на mock-транспортах/fixtures; это не
  независимое подтверждение физического устройства. Synthetic responder,
  legacy default и ACK-only не выдаются за независимое подтверждение gap.
- **Per-model поверхности:** JVM/Robolectric presenter projection и notification
  builder выполнены для всех 40 реальных подтверждённых каталогов; отдельный
  Compose/launcher-widget прогон для каждой модели на эмуляторе не выполнялся.
- **A3909:** custom curve с ненулевыми gains остаётся ACK-only `Accepted` по
  контракту #425; только нулевая custom-кривая (включая restore `None`) может
  подтверждаться свежим state и давать `Applied`.
- **Нормализации:** полная шкала пресетов/Equalizer, кнопочные Select →
  OptionalSelect, A3945 disabled → None. A3954 airplane/wind/detection теперь
  реально публикуются в shared-каталоге и Desktop/CLI matrix; A3876 Lights
  восстановлена; A3951 submodes/A3955 immersive/A3028-3029 autoPowerOff/A3931-3935
  buttons/A3909 batteryLeft остаются gap.

## Передача #276

Default backend остаётся legacy. Закрытый режим включается **явно**:

1. В `Settings` приложения (или через `SharedPreferences("preferences")`, ключ
   `modularSession`) включить тумблер **«Modular session (closed pilot)»**
   (`Preferences.modularSession`). Для виртуальной Liberty 4 Pro отдельный
   экран «Modular session pilot» открывает demo; для телефона нужен реальный
   сохранённый A3954, не demo-запись.
2. Собрать кандидат из принятой ревизии (не из промежуточной ветки до merge)
   существующим signing-ключом:
   `python scripts/release.py build android --abi arm64-v8a`
   (PowerShell: см. `docs/build-android.md#release-or-preview-apks`; нужен
   `android/openscl4-keystore.properties`). Зафиксировать SHA исходников,
   SHA-256 APK, ABI/API, версию/versionCode и сертификат; **не публиковать**
   MAC, серийники, имена источников и содержимое пользовательских данных.
3. До установки сохранить снимок данных 1.x (включая 1.0.2): устройства,
   профили EQ, быстрые пресеты, слоты уведомлений, настройки виджета.
   Проверить совпадение package/applicationId и сертификата подписи и рост
   `versionCode`. Установить подписанный APK поверх (`adb install -r`, без
   `adb uninstall` и без очистки данных), затем запустить приложение и
   убедиться, что данные 1.x на месте.
4. Включить тумблер, выбрать **сохранённый реальный A3954**, проверить:
    - один сокет/одна сессия, отсутствие legacy-контроллера и отсутствие
      demo-подмены при отказе реального транспорта;
    - обратимую запись (например, режим NoiseCanceling → Normal → исходный),
      подтверждение по свежему чтению и возврат исходного значения; аналогично
      LDAC/EQ; A3062 — сохранение EQ при смене режима, A3949 — один наушник;
    - уведомление, виджет, плитку LDAC, слоты уведомлений (Settings →
      Notification controls), профили/пресеты, поворот/фон/повторный вход/
      отмену/смену устройства;
    - обрыв RFCOMM при активном ACL (30-секундное окно, восстановление даже при
      выключенном автозапуске, запись только после свежей синхронизации;
      явное отключение отменяет попытки), затем выключить тумблер и проверить,
      что legacy-путь по-прежнему работает.
5. Результаты #276 оформить таблицей SHA → APK SHA-256 → API/ABI →
   модель/прошивка → источник ответа → факт восстановления данных; скриншоты
   и логи обезличить. #276 остаётся открытой; #431 ничего не закрывает.

## Ссылки CI

- PR: https://github.com/SckraT/OpenSCL4/pull/464
- Checks PR: https://github.com/SckraT/OpenSCL4/pull/464/checks
- Запуски ветки: https://github.com/SckraT/OpenSCL4/actions?query=branch%3Acodex%2Fandroid-431-parity

Workflow `test-android` по-прежнему запускает `model_parity_android.py --check --strict`,
поэтому на честном gap-состоянии он ожидаемо красный; это не скрывается.
Промежуточные/итоговые SHA и CI-статусы — в Checks PR #464 и в отчёте координатору.

## Обновление #465: решение владельца 17.12.2026 и контракт A6.1

Хронология выше сохранена без изменений: отказ владельца **16.12.2026** от
Android-исключений пяти технических групп и удаление `OD-002`/`AEXC-002…005`
остаются историческим фактом; `OD-001` (#138) и capability-level `AEXC-001`
остаются единственным исключением. **17.12.2026** владелец в
[комментарии #431](https://github.com/SckraT/OpenSCL4/issues/431#issuecomment-7800235061)
уточнил доказательную базу виртуальной приёмки для семи зависимых моделей:
допустимы legacy OpenSCL4/OpenSCQ30 и независимые протокольные фикстуры с
явным происхождением, версией, вариантом состояния, реконструкцией и границей
доказательства; условная доступность проверяется в положительных и
отрицательных вариантах (60/67/70 байт, TWS, включённые/смешанные жесты,
прошивка, unknown/absent); для A3955 разрешена ACK-only запись (`Accepted`,
`Unconfirmed`, без вымышленного `Applied`/текущего значения). Решение не
создаёт исключений, не меняет приватность #138/AEXC-001/OD-001, не наследует
Desktop/CLI-исключения и не переводит ни одну строку или capabilityGap в
`verified` авансом.

### Контракт #465 и baseline

- Draft PR #472 (тикет #465): ветка `codex/android-465-a61-contract`, база
  `codex/android-431-parity` (`a99bef6b27600aa73ad2cc84cb3f943760656cf9`);
  итоговый SHA и CI — в PR/Checks #472. Матрица, `ownerDecisions`, исключения,
  `blockingA6`, знаменатель Desktop/CLI (`3403/3403`) и strict-гейт не
  ослаблены.
- **Baseline-карта**: [`docs/model-parity-android-baseline.json`](../model-parity-android-baseline.json)
  — неизменяемая карта `model → capability → rows → evidence` на контрактном
  BASE SHA: 40 кодов, 160 модельных + 34 прикладные строки = 194, 167 verified
  (99 read + 34 write + 34 прикладные), 27 gap (21 read + 6 write), 0
  row-level exception, 0 unknown; 82 capabilityGaps = 63 resolved + 19 gap;
  123 записи capability-level AEXC-001 (120 serialNumber + 3 caseSerialNumber
  A3954); единственный owner decision OD-001. `--check` A0 зелёный;
  `--check --strict` по-прежнему ожидаемо exit 1: **46 blocking = 27 row gap +
  19 open capabilityGap**.
- **Семь моделей (27 строк / 19 открытых capabilityGaps / 46 блокеров)**:
  A3028 и A3029 — по 4 строки и 1 `autoPowerOff` (5+5=10); A3909 — только 3
  read-строки и 1 `batteryLevelLeft` (write-settings уже verified; всего 4);
  A3931 и A3935 — по 4 строки и 6 жестов (10+10=20); A3951 — 4 строки и 3
  submode-capability (7); A3955 — 4 строки и 1 `immersiveExperience` (5).
  Числа блокеров в тикетах #466–#470 включают строки и открытые capabilityGaps
  вместе; отдельные строки: 8+3+8+4+4=27, capabilityGaps: 2+1+12+3+1=19.
  Для A3955 в базе все четыре строки — gap; контракт #470 после реализации
  требует подтверждения неизвестного состояния при чтении и ACK-only записи.
- **Формат фикстур/доказательств**: реестр
  [`docs/model-parity-android-fixtures.json`](../model-parity-android-fixtures.json)
  (schemaVersion 1; в #465 пуст, записи добавляют #466–#470 вместе с
  реализующим тестом) и валидатор
  [`scripts/model_parity_android_contract.py`](../../scripts/model_parity_android_contract.py)
  (`validate_fixture_record`, `validate_fixture_registry`,
  `validate_handoff`). Запись задаёт `id`, `model`, `capability`, `state`
  (`variant`, `lengthBytes`, `firmware`, `tws`, `flags`, `unknownOrAbsent`),
  `provenance` (`kind`: `legacy_reference`/`independent_reference`/
  `reconstruction`/`hardware_capture`, `legacySource` с путём/символом/ревизией/
  https-ссылкой, `origin`, `masking`, `basis`, для capture —
  `captureReference`), `expected` (`availability`, `read`, `write` с
  `outboundBody`/`outcome`/`stateAfter`, `basis`), `evidenceBoundary` и
  `test:путь::символ`. Реконструкция обязана быть помечена `reconstruction`;
  не-hardware фикстура обязана явно отрицать аппаратный захват. `outcome`
  поддерживает `Applied`/`AlreadyInState` (read-back), `Accepted`/`Unconfirmed`
  только для A3955 `immersiveExperience` (ACK-only), `RejectedBeforeFrame`/
  `Unavailable` для отказа до кадра и `NotApplicable`. Для A3955
  `immersiveExperience` при `availability: Available` (или
  `write.state: available`) обязательны `read: unknown` и только
  `Accepted`/`Unconfirmed` без `stateAfter`; при `Unavailable`/`ReadOnly`/
  `Absent` разрешены `read: absent|not_applicable` и соответствующий
  отказ/`not_applicable` без выдуманного значения (для `ReadOnly` — не
  `present`). Согласованность состояний: `Unavailable` требует
  `read: absent|not_applicable` и `write: refused|not_applicable` без тела;
  `Absent` — `read: absent|not_applicable` и `write: not_applicable|refused`;
  `ReadOnly` — `read: present` (кроме отрицательного A3955) и `write` не
  `available`; для `Available` control нужен `read: present`, для
  `information` — `write: not_applicable` и `read: present`, для `action` —
  `read: not_applicable`; `stateAfter` допустим только для
  `Applied`/`AlreadyInState`. Отрицательные сценарии других моделей (lost ACK,
  unknown value) — обычные unit-тесты, не ACK-only/`unknown` fixture-записи.
  `basis` разрешается только через legacy `lib/src/devices/`, allowlist трёх
  независимых protocol/legacy-документов (`core/data/README.md`,
  `docs/device-development.md`, `docs/history/upstream.md`) с точным
  заголовком/строкой, pinned BASE allowlist 92 файлов `core/data/` и
  `docs/model-parity-android-legacy-demo.json` с точным top-level JSON key (или
  точной строкой текста; бинарные не принимают substring), и
  `matrix:docs/model-parity-1.2.json#…`; новые oracle-файлы в `core/data/`
  допускаются только интегратором/ревью, не тикетом. Произвольные
  `docs/*`/`docs/evidence/*`, изменяемые этим PR, `transports/mock/`,
  `lib/src/client/`, `core/crates/`, `android/`, `scripts/`, `docs` как тест и
  якоря вроде `::the`/`::A3028 and A3029` отклоняются. Записи не содержат
  MAC-литералов, 16-символьных serial-подобных литералов и локальных
  абсолютных путей; fixture для `serialNumber`/`caseSerialNumber` запрещён
  (приватность AEXC-001). Все правила покрыты отрицательными тестами на копиях
  записи, включая структурно неверные типы без traceback.
- **Общий harness**: [`android/src/modular/parity_contract.rs`](../../android/src/modular/parity_contract.rs)
  вынесен из `parity_tests.rs` и переиспользуется #466–#470:
  `open_case_with`/`open_recording` (виртуальный `TransportProvider` →
  `RecordingProvider` → `ModularSessionService` → `SessionRunner`/`SessionHandle`
  → Rust-мост), `SentFrames`/`bodies`, `RewriteProvider`/
  `rewrite_state_body_byte`, `write_setting`, `wait_for`, `snapshot_of`,
  `catalog_entry`, JSON-хелперы. Явный контракт отсутствий:
  `SnapshotVariant::new(model, variant, expected_absent)` +
  `with_presentation_omitted`, `validate_catalog_absence`/
  `assert_catalog_absence`. Глобального разрешения пропусков по коду модели нет:
  helper принимает конкретный вариант состояния и список отсутствующих
  capability; пропуск без объяснения, появление заявленной отсутствующей
  capability, неизвестный id, пустое имя и двойное объяснение отклоняются.
  Базовый снимок использует только `baseline-legacy-demo-v1`
  (`baseline_snapshot_variant`); 77 явных базовых отсутствий = 40 serialNumber +
  1 caseSerialNumber + 17 dualConnectionsDevices-peer + 19 открытых gap-возможностей.
  I/O-путь Kotlin/UniFFI остаётся прежним: JVM-тесты с реальными
  сгенерированными привязками (`ModularCatalogTest`,
  `ModularSleepEndToEndTest`, `ModularParitySurfacesTest`), Robolectric/Compose
  и AVD отделяются от Rust-вызова методов моста; второй транспорт/парсер в
  Kotlin не добавляется. Генерация UniFFI-сигнатур не менялась.
- **Границы и передача**: модельные ветки #466–#470 добавляют собственные
  Android-тест-модули (`parity_a3028_a3029_tests.rs`, `parity_a3909_tests.rs`,
  `parity_a3931_a3935_tests.rs`, `parity_a3951_tests.rs`,
  `parity_a3955_tests.rs`) и записи своих фикстур; общие матрицу
  (`docs/model-parity-android.json`), реестр исключений, `ownerDecisions`,
  baseline, счётчики, общий harness и глобальные baseline/progress-тесты
  меняет только интегратор #471. Передача строк —
  `validate_handoff`-JSON (`ticket`, `contractSha`, `models[].rows` с
  operation/callSite/status `verified` + `test:…`, `models[].capabilityGaps`
  со status `resolved` + `test:…`, `fixtures`); целевые строки и
  capabilityGaps обязаны быть сейчас `gap`, переходы только `gap→verified` и
  `gap→resolved`, дубли модели/строки/capabilityGap и повторное применение уже
  `verified`/`resolved` цели отклоняются, `ticket` — только #466–#470; ссылки
  — реальные исполняемые тесты Android/lib/core/transports. Интегратор
  применяет по ключам, пересчитывает матрицу/счётчики и пересобирает
  сгенерированный `android-parity-snapshots.json`.
- **Тесты baseline/progress**: `BaselineSnapshotTest` в
  [`scripts/tests/test_model_parity_android.py`](../../scripts/tests/test_model_parity_android.py)
  проверяет неизменяемую baseline-карту и её точные 40/194/167/27/46,
  82/63/19, 123/AEXC-001, OD-001 и раскладку семи моделей; мутации портят
  копию baseline (строка, capability, обманная ссылка, счётчик).
  `CurrentProgressTest` проверяет текущую матрицу: состав и знаменатели,
  монотонные переходы только с разрешающимися `test:`/`run:`, запрет регрессии
  и новых исключений, а также фактический `--check --strict` (красный с текущим
  числом, пока есть gap; зелёный при нуле). После #471 baseline-тесты остаются
  зелёными, progress-тесты проходят без «вечно красного» теста, а negatives
  ловят пропуск строки, неверную/обманную ссылку, неподтверждённое значение и
  необоснованное исключение.

### Проверки #465 (локальные, этот SHA)

Команды выполняются из корня worktree:

| Команда                                                                                                       | Результат                                                                                                |
| ------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------- |
| `cargo test --locked -p openscq30-android -p openscl4-profiles`                                               | PASS: `openscq30-android` 176 (включая 7 helper-тестов и baseline-тест), `openscl4-profiles` 7, 0 failed |
| `cargo test --locked -p openscl4-models -p openscl4-session -p openscl4-transport-mock`                       | PASS (планово; полный лог в PR/CI)                                                                       |
| `cargo clippy --locked -p openscq30-android --all-targets -- -D warnings`                                     | PASS                                                                                                     |
| `cargo fmt --all --check`                                                                                     | PASS                                                                                                     |
| `python -B -m unittest discover -s scripts/tests`                                                             | PASS: 270 тестов (включая negative-мутации после всех ревью)                                             |
| `python -B scripts/model_parity_android.py --check`                                                           | PASS A0; `46 blocking item(s) remain for A6: 27 row gap(s), 19 open capabilityGap(s)`                    |
| `python -B scripts/model_parity_android.py --check --strict`                                                  | EXPECTED FAIL exit 1; `46 blocking item(s) in A6 strict mode (27 row(s), 19 open capabilityGap(s))`      |
| `python -B scripts/model_parity_surfaces.py --check`                                                          | PASS; Desktop/CLI 3403/3403 без изменений                                                                |
| `python -B -m py_compile scripts/model_parity_android_contract.py scripts/tests/test_model_parity_android.py` | PASS                                                                                                     |

TDD-лог: RED Rust helper (не хватало `SnapshotVariant`/`validate_catalog_absence`)
и RED Python contract/baseline-тестов (отсутствовали baseline/contract-модуль)
сохранены в логах прогона вне репозитория (RED/GREEN-логи); GREEN-логи —
там же. CI на точном контрактном SHA — в Checks PR #472; аппаратная приёмка
#276 не запускалась и не заявляется. Ограничения: baseline-карта исторична и
не заменяет закрытие 19 capabilityGaps / 27 строк в #466–#471; синтетические
виртуальные фикстуры не являются аппаратным замером; Android-эмулятор/Compose
в #465 не пересобирались, так как Kotlin/UI и UniFFI-сигнатуры не менялись.

### Исправления после независимого ревью PR #472 (P1/P2/P3)

Независимые ревью PR #472 (HEAD `2e3a8387a`) вернули P1/P2/P3; все замечания
исправлены в новом коммите ветки (итоговый SHA — в PR/Checks #472). Числа
матрицы не менялись: 40 кодов, 194 строки, **167 verified, 27 gap, 0 row
exception, 0 unknown, 82 capabilityGaps = 63 resolved + 19 gap, 123 записи
AEXC-001, `blockingA0=0`, `blockingA6=46`**. `--check` A0 зелёный,
`--check --strict` по-прежнему exit 1 ровно с 46 блокерами; Desktop/CLI
3403/3403; приватность #138/AEXC-001/OD-001 и исторический отказ 16.12.2026
сохранены.

1. **P1 — ACK-only только A3955/`immersiveExperience`.** В
   `validate_fixture_record`/`_validate_expected` `Accepted`/`Unconfirmed`,
   `read: unknown` и отсутствие `stateAfter` разрешены исключительно паре
   A3955/`immersiveExperience` при Available (она обязана читать `unknown` и не
   заявлять `stateAfter`/`Applied`; отрицательные availability уточнены в round 3). Для всех остальных доступных записей требуются
   `Applied` или `AlreadyInState` с непустым `stateAfter` (подтверждение
   чтением/независимым измеренным ответом), полным телом/командой, либо явный
   `refused` с `RejectedBeforeFrame`/`Unavailable` без тела. Negative-тесты:
   A3028/`autoPowerOff` с `Accepted`/`Unconfirmed` отклоняется даже с
   выдуманным `stateAfter`; A3955 с `Applied`/`stateAfter`/`read: present`
   отклоняется; положительные `Accepted`, `Unconfirmed` (A3955) и
   `Applied`/`AlreadyInState` (read-back) проходят.
2. **P2 — согласованность availability/read/write.** Добавлены явные правила:
   `Unavailable` → `read: absent|not_applicable`, `write: refused|not_applicable`,
   исход `Unavailable`/`RejectedBeforeFrame`/`NotApplicable`, без тела;
   `Absent` → `read: absent|not_applicable`, `write: not_applicable` +
   `NotApplicable`; `ReadOnly` → `read: present`, запись только
   `not_applicable`/явный отказ без кадра (не `available`); `Available` →
   control `read: present`, information `write: not_applicable` +
   `read: present`, action `read: not_applicable`; `stateAfter` допустим
   только для `Applied`/`AlreadyInState`. Negative-тесты покрывают
   `Unavailable + read.present + write Applied`, `ReadOnly + write Applied`,
   `ReadOnly + read.absent`, `Absent + read.present`, `unknown` вне ACK-only,
   `stateAfter` при отказе; положительные согласованные комбинации проходят.
3. **P2 — oracle вне документов тикета.** В `basis` (provenance и expected)
   `doc:` теперь только allowlist независимых protocol/legacy-документов
   (`core/data/README.md`, `docs/device-development.md`,
   `docs/history/upstream.md`), `fixture:` — только `core/data/` или
   `docs/model-parity-android-legacy-demo.json`. Изменяемые этим PR
   `docs/model-parity-android.md`, `docs/evidence/*`, произвольные `docs/*`,
   mock, код под тестом и `scripts/` отклоняются; правила описаны в docs и
   покрыты negative-тестами. Существующие `doc:core/data/README.md` и
   `fixture:core/data/…` остаются допустимыми.
4. **P2 — структурные TypeError устранены.** `validate_fixture_record`
   (model/capability/…), `validate_fixture_registry_data`,
   `validate_handoff` (code/operation/callSite/capability/…), baseline
   validator в `test_model_parity_android.py` проверяют типы до словарных
   ключей/множеств и возвращают списки ошибок; negative-тесты с `model: []`,
   `code: []`, `capability: []`, list/dict в полях, `models: []/{}` и
   повреждёнными baseline-узлами не дают traceback/TypeError.
5. **P2 — handoff: только одно применение.** `validate_handoff` требует, чтобы
   целевая строка была сейчас `gap` (переход `gap→verified`), а
   capabilityGap — `gap` (переход `gap→resolved`); уже `verified`/`resolved`
   цель, дубли модели/строки/capabilityGap и неверные статусы отклоняются.
   Положительный handoff проверяется на синтетической копии матрицы с
   открытыми gap (остаётся зелёным после #471); negative-тесты покрывают
   повторное применение, дубли и ошибки переходов.
6. **P3.** `ticket` handoff ограничен только `#466–#470` (тикет матрицы #431
   отклоняется); baseline-тест требует точные `baseSha`
   `a99bef6b27600aa73ad2cc84cb3f943760656cf9` и `matrixRevision`
   `6ffbed9c3f25a13d8ee49e5377dcf43092dd2192`, а также мутации
   `legacyDriver`/происхождения. Приватность усилена: `_check_no_private_literals`
   отклоняет MAC-литералы, локальные абсолютные пути и 16-символьные
   serial-подобные литералы; fixture для `serialNumber`/`caseSerialNumber`
   запрещён; negative-тесты MAC/путь/SN и serial-capability добавлены.

**Повторные проверки после исправлений (локально):** `cargo fmt --all --check` —
PASS; `cargo clippy --locked -p openscq30-android -p openscl4-profiles
--all-targets -- -D warnings` — PASS; `cargo test --locked -p openscq30-android
-p openscl4-profiles` — PASS: 176 + 7, 0 failed; `python -B -m unittest
discover -s scripts/tests` — PASS: **266** тестов; модульный
`test_model_parity_android` — PASS: **135** тестов; `--check` A0 — PASS (46
blocking remain); `--check --strict` — EXPECTED exit 1 (27 row + 19 open
capabilityGap = 46); `model_parity_surfaces.py --check` — PASS 3403/3403;
`py_compile` и Prettier — PASS. RED review-fix тестов до реализации и GREEN
после — в логах вне репозитория. CI на новом SHA и итоговый SHA — в
PR/Checks #472; аппаратная #276 не запускалась.

### Повторное ревью PR #472 (round 3): P2/P3

После второго ревью Spec — merge, Standards вернул один узкий P2 и два P3;
исправления внесены в новый коммит ветки (итоговый SHA — в PR/Checks #472).
Числа матрицы снова не менялись: **167 verified / 27 gap / 0 row exception /
0 unknown, 82 capabilityGaps = 63 resolved + 19 gap, 123 AEXC-001,
`blockingA6=46`**; `--check` A0 зелёный, `--check --strict` exit 1 ровно с 27
строками и 19 открытыми capabilityGaps; Desktop/CLI 3403/3403.

1. **P2 — ACK-only не ломает отрицательные варианты A3955.** Требование
   `read: unknown` и ACK-only (`Accepted`/`Unconfirmed`, без `stateAfter`)
   применяются к A3955/`immersiveExperience` только при `availability:
Available` (или `write.state: available`). Для `Unavailable`, `ReadOnly` и
   `Absent` разрешены `read: absent|not_applicable` и соответствующий
   `refused`/`not_applicable` без выдуманного значения; `present`/`unknown` и
   доступная запись при отрицательной доступности отклоняются. Positive-тесты:
   все три отрицательные доступности × `absent`/`not_applicable` ×
   `not_applicable`/`refused` проходят; positive ACK Available (`Accepted` и
   `Unconfirmed`) остаётся обязательным и проходит, `Applied`/`stateAfter`/
   `present` при Available отклоняются.
2. **P3 — pinned oracle allowlist и точные якоря.** Зафиксирован
   `ORACLE_BASE_SHA = a99bef6b27600aa73ad2cc84cb3f943760656cf9`:
   `doc:` — только три pinned-документа с якорем, равным точному
   заголовку/строке (не подстроке); `fixture:` — только pinned allowlist 92
   существующих файлов `core/data/` и `docs/model-parity-android-legacy-demo.json`
   с точным top-level JSON key (или точной строкой текста; бинарные — без
   substring). Новый файл-оракул, созданный тикетом в `core/data/`, отклоняется;
   новые oracle-файлы вносятся только интегратором/ревью через изменение
   allowlist. Negative-тесты: `::the`, обрезанный заголовок `::A3028 and
A3029`, отсутствующий якорь, substring-ключ `::legacy`, новый
   `core/data/ticket-created-oracle.json`; существующие `core/data/README.md`,
   `core/data/a3028-a3029-mode-reference.json` и legacy-demo проходят.
3. **P3 — отрицательные сценарии других моделей.** В docs явно зафиксировано:
   ACK-only/`unknown` зарезервированы для A3955/`immersiveExperience`; lost ACK
   и unknown value других моделей проверяются обычными unit-тестами и не
   описываются fixture этого формата; fixture не выставляет `verified` и не
   ослабляет приёмку.

**Повторные проверки round 3 (локально):** `python -B -m unittest discover -s
scripts/tests` — PASS: **270** тестов; модульный
`test_model_parity_android` — PASS: **139** тестов; A0 `--check` — PASS (46
blocking remain); `--check --strict` — EXPECTED exit 1 (27 row + 19 open
capabilityGap = 46); `model_parity_surfaces.py --check` — PASS 3403/3403;
Prettier и `py_compile` — PASS; Rust-код не менялся (предыдущие fmt/clippy/
cargo-тесты остаются зелёными, CI проверяет на новом SHA). RED новых тестов
до реализации и GREEN после — в логах вне репозитория. CI на новом SHA — в
PR/Checks #472.

## A6.1 (#471): сведение #465–#470 и финальная матрица 194/194

### База, ветки, PR и карта интеграции

- Worktree `D:\OpenSCL4-wt\android-471-integration`, ветка
  `codex/android-471-a61-integration`, база — CONTRACT_SHA
  `f88cc080e1807a891b0cffd1379e66639417b695` (ветка #465, содержит #464
  `a99bef6b27600aa73ad2cc84cb3f943760656cf9`). Draft PR:
  [#478](https://github.com/SckraT/OpenSCL4/pull/478)
  (`codex/android-471-a61-integration` → `codex/android-431-parity`; удалённая
  вершина базы на момент интеграции —
  `a99bef6b27600aa73ad2cc84cb3f943760656cf9`). Head интеграционного коммита —
  `b4bbffc9860181b22b7026f5828a97872636c913`; отчёт дополняет его без
  изменения кода, итоговая вершина — в Checks #478.
- **#471 уже включает #465**: PR #472 не мержится и не применяется повторно;
  его коммиты (`182555dbf`, `4501cc4d4`, `2e3a8387a`, `020bd216f`, `f88cc080e`)
  уже в базе интеграции. Модельные PR #473 (#466), #477 (#467), #475 (#468),
  #474 (#469), #476 (#470) остаются draft; их проверенные вершины влиты
  merge-коммитами (обычные, без force; первый родитель — предыдущая вершина
  интеграции, второй — вершина тикета):

| Тикет | Вершина тикета                             | Merge-коммит                               | Родители                                                                                |
| ----- | ------------------------------------------ | ------------------------------------------ | --------------------------------------------------------------------------------------- |
| #466  | `048efce322f9753332e9a739062a6c99e378caea` | `e48e8b0e19bd2415a928d186464f38bc98dcce5b` | `f88cc080e1807a891b0cffd1379e66639417b695` + `048efce322f9753332e9a739062a6c99e378caea` |
| #467  | `8e8aca1e0338a56a9201740b3003a420e0ff0f5f` | `9edd2eb01a9d0473f43e0a75bdee9b115428b6a2` | `e48e8b0e19bd2415a928d186464f38bc98dcce5b` + `8e8aca1e0338a56a9201740b3003a420e0ff0f5f` |
| #468  | `fb8cd898f329bd97e301b02fe92c693ce17daeb0` | `994e26b6471222c5a58ba6422e6132e92a192427` | `9edd2eb01a9d0473f43e0a75bdee9b115428b6a2` + `fb8cd898f329bd97e301b02fe92c693ce17daeb0` |
| #469  | `8f611756c34bbccf35e342c474efddc60cc12c90` | `086ebb136a61fb1bfed163421845b6e7b96538e9` | `994e26b6471222c5a58ba6422e6132e92a192427` + `8f611756c34bbccf35e342c474efddc60cc12c90` |
| #470  | `a653d74a1bb7ee0ae8b73d4571f065bac4ef07a5` | `e6279990c24f26b967b8b477415059906357a879` | `086ebb136a61fb1bfed163421845b6e7b96538e9` + `a653d74a1bb7ee0ae8b73d4571f065bac4ef07a5` |

Перед слиянием проверена ancestry всех пяти вершин от `f88cc080e…` и
совпадение с SHA, принятыми обоими ревью.

### Конфликты и решения

- `android/src/modular/mod.rs` — оставлены все пять `mod parity_*` под
  `#[cfg(test)]` (плюс общий `parity_contract`). При механическом сведении
  атрибут `#[cfg(test)]` перед `parity_contract` был потерян; `cargo check
--locked --workspace --all-targets` это поймал (`tempfile` в не-тестовой
  сборке), исправлено: `#[cfg(test)] mod parity_contract;`. Повторный
  `cargo check` — exit 0.
- `docs/model-parity-android-fixtures.json` — append-only объединение записей:
  **59** = 7 (#466) + 8 (#467) + 36 (#468) + 4 (#469) + 4 (#470); id
  уникальны, 21 `legacy_reference` + 38 `reconstruction`.
- `android/src/modular/parity_tests.rs` — обе записи
  `SHARED_CATALOG_ADDITIONS` (`A3951`: `customNoiseCanceling`,
  `noiseCancelingMode`, `transparencyMode`; `A3955`: `immersiveExperience`);
  `baseline_expected_absent` больше не содержит A3951/A3955 и сведён к **73**
  записям (40 serial + 1 caseSerial + 17 peer + 15 оставшихся gap-возможностей),
  `open_entries` — к **15**; ожидания по моделям: A3951 — 1, A3955 — 2,
  A3931/A3935 — по 7, A3028/A3029 — по 2, A3909 — 2.
- `android/app/src/test/resources/android-parity-snapshots.json` —
  пересобран штатным генератором (`A6_WRITE_SURFACE_FIXTURE=1` в
  `all_forty_models_match_the_reference_snapshot_availability_and_publish_the_surface_fixture`):
  40 моделей, **1079** записей каталога против 1075 на контракте (+3 A3951,
  +1 A3955). Тест зелёный.
- Общие Kotlin-тесты сведены без потери сторон: в
  `ClosedModeSystemSurfacesRobolectricTest.kt` сохранены A3909- и
  A3931/A3935-тесты и добавлен A3955-тест, импорт `toWidgetState` из #470;
  в `ModularDeviceSettingsScreenUiTest.kt` — A3909 и A3955; в
  `android/app/build.gradle.kts` — оба Robolectric-фильтра
  (`ModularA3028A3029RobolectricTest`, `ModularA3951SubmodesRobolectricTest`).
- `lib/src/client/catalog.rs`, `catalog/helpers.rs`, `quick_presets.rs` и
  Kotlin `Setting::ActionSelect`/`ModularSettingsWriter`/`SettingWidget`/
  `SoundSettingEditor`/`ModularDeviceNotification` сведены автоматически;
  обе стороны проверены сборкой и тестами.

### Handoff и итоговая матрица

Все пять исходных handoff-файлов (#466–#470) прошли `validate_handoff` с
нулём ошибок. К `docs/model-parity-android.json` применены ровно один раз
**27 строк** (`gap → verified`) и **19 capabilityGaps** (`gap → resolved`) с
`test:`-доказательствами из handoff: #466 — 8 строк + 2 cap; #467 — 3 read +
1 cap (write A3909 уже был verified); #468 — 8 строк + 12 cap; #469 — 4
строки + 3 cap; #470 — 4 строки + 1 cap. Baseline-карта
[`model-parity-android-baseline.json`](../model-parity-android-baseline.json)
не переписывалась.

| Показатель                      |                     Baseline (#465) |                    Итог #471 |
| ------------------------------- | ----------------------------------: | ---------------------------: |
| Модельные коды                  |                                  40 |                           40 |
| Строки                          | 194 = 160 модельных + 34 прикладные |               194 = 160 + 34 |
| `verified`                      |                                 167 |                      **194** |
| `gap` / `exception` / `unknown` |                          27 / 0 / 0 |                **0 / 0 / 0** |
| `capabilityGaps`                |           82 = 63 resolved + 19 gap | **82 = 82 resolved + 0 gap** |
| capability-level `AEXC-001`     |                                 123 |                          123 |
| `ownerDecisions`                |                              OD-001 |                       OD-001 |
| `blockingA0` / `blockingA6`     |                              0 / 46 |                    **0 / 0** |
| `--check` / `--check --strict`  |                               0 / 1 |                    **0 / 0** |
| Desktop/CLI surfaces            |                           3403/3403 |      3403/3403 (не менялись) |

Вклад по тикетам/моделям (строки, возможности, фикстуры, основные тесты):

| Тикет | Модели       | Строки |                                                                                                          CapabilityGaps |     Фикстуры | Доказательства                                                                                                                                                                                                                                                                                                                                           |
| ----- | ------------ | -----: | ----------------------------------------------------------------------------------------------------------------------: | -----------: | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| #466  | A3028, A3029 |  4 + 4 |                                                                                                  1 + 1 (`autoPowerOff`) |    4 + 3 = 7 | `android/src/modular/parity_a3028_a3029_tests.rs`, `ModularA3028A3029AutoPowerOffTest.kt`, `ModularA3028A3029RobolectricTest.kt`; 67-байтный masked legacy-пример A3028 (`01 86` → свежий `01 01`), реконструкция A3029, отрицательные 60/70-байтные варианты, invalid/old/lost confirmation                                                             |
| #467  | A3909        | 3 read |                                                                                                  1 (`batteryLevelLeft`) |            8 | `parity_a3909_tests.rs`, `ModularA3909BatteryTest.kt`, `core/crates/session/tests/a3909_battery.rs`, Robolectric-поверхности; исходный disconnected capture (левый `0xFF` → отсутствие), реконструкции both/right-only/left-only/absent, переходы both→one→both без stale/0 %; write-строка уже verified                                                 |
| #468  | A3931, A3935 |  4 + 4 | 6 + 6 (`leftSinglePress`, `rightSinglePress`, `leftDoublePress`, `rightDoublePress`, `leftLongPress`, `rightLongPress`) | 18 + 18 = 36 | `parity_a3931_a3935_tests.rs`, `A3931A3935GesturesEndToEndTest.kt`, `core/crates/session/tests/a3931_family.rs`; disabled reference + enabled/mixed реконструкции, `04 81 → 04 83`, TWS-половина, потерянное подтверждение                                                                                                                               |
| #469  | A3951        |      4 |                                                    3 (`noiseCancelingMode`, `transparencyMode`, `customNoiseCanceling`) |            4 | `parity_a3951_tests.rs`, `ModularA3951SubmodesTest.kt`, `ModularA3951SubmodesRobolectricTest.kt`, `core/crates/models/tests/a3951_submodes.rs`, `core/crates/session/tests/a3951_submodes.rs`, CLI-тесты; `06 81` по свежему снимку, ANC Transport/Outdoor/Indoor/Custom 0–10, FullyTransparent/VocalMode, `0xFF`, сохранение EQ/соседей, свежий `01 01` |
| #470  | A3955        |      4 |                                                                                               1 (`immersiveExperience`) |            4 | `parity_a3955_tests.rs`, `ModularA3955ImmersiveTest.kt`, `core/crates/session/tests/a3947_a3955.rs`, `ModularSettingsWriterTest.kt`; `Setting::ActionSelect`, `12 81` тела 0/1/2, ACK→`Accepted`, потеря ACK→`Unconfirmed`, без `Applied`/`AlreadyInState`, неизвестное текущее значение на Compose/уведомлении/виджете                                  |

`EXC-011` (Desktop/CLI exception для трёх A3951 sub-mode) после #469
технически устарел: сессионная команда выбора появилась, общий каталог
публикует эти настройки и в CLI/desktop-pilot (обновлённые CLI-тесты #469
это подтверждают). Матрицы Desktop/CLI и `docs/model-parity-surfaces.json` в
#471 не менялись, Desktop-приёмка не объявляется; снятие `EXC-011` остаётся
решением владельца Desktop/CLI. Android-гейт на это не опирается.

### Регрессии F1–F3 и S2–S4

- **F1 (#422 cold presence)** —
  `DeviceServiceConnectionsTest.coldPresenceWaitsForServiceOwnershipAndClosesExactlyOnce`
  (плюс связанные тесты #422) сохранён и входит в
  `:app:testX86_64DebugUnitTest`: cold presence ждёт ownership службы и
  закрывает попытку ровно один раз.
- **F2 (#430 surface disconnect)** —
  `ClosedModeSystemSurfacesRobolectricTest.surfaceDisconnectReachesTheRuntimeReceiverOfABoundService`
  сохранён в сведённом Robolectric-тесте: Disconnect из surface/уведомления
  доходит до runtime receiver привязанной службы.
- **F3 (#426 notification slots)** —
  `OpenSCQ30RootViewModelTest.deletingStoredPresetClearsNotificationSlotsOfBothModelSpellings`
  и `aFailedNotificationSlotCleanupIsReportedInsteadOfSwallowed`: после
  удаления пресета `modularPilotSurfacePresenter.refresh()` вызывается ровно
  один раз (и при ошибке очистки тоже).
- **S2–S4** (Codex-находки PR #464) сохранены в базе и прогнаны:
  S2 — `a3954_parity.rs::an_airplane_mode_read_back_mismatch_is_typed_and_keeps_the_confirmed_controls`
  и `catalog_tests.rs::a3954_airplane_mode_mismatch_is_unconfirmed_and_keeps_the_confirmed_controls`;
  S3 — `parity_tests.rs::a3954_four_byte_golden_detects_every_neighbour_and_expected_body_mutation`
  и `a3954_restored_airplane_and_wind_controls_are_confirmed_and_reversible`;
  S4 — `TestEvidenceReferenceTest` (Python) и строгий `test:`-резолвер.

### Проверки на итоговом SHA

Команды выполняются из корня worktree; результаты ниже — на вершине
интеграции (SHA — в PR/Checks #478).

| Команда                                                                                                                                                                                                                                                                                    | Результат                                                       |
| ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | --------------------------------------------------------------- |
| `cargo fmt --all --check`                                                                                                                                                                                                                                                                  | PASS                                                            |
| `cargo check --locked --workspace --all-targets`                                                                                                                                                                                                                                           | PASS (после исправления `#[cfg(test)]` у `parity_contract`)     |
| `cargo clippy --locked --all-targets -p openscq30-lib -p openscq30-desktop -p openscq30-android -p openscq30-cli -p openscl4-transport -p openscl4-protocol -p openscl4-transport-mock -p openscl4-models -p openscl4-session -p openscl4-profiles -p openscl4-diagnostics -- -D warnings` | PASS                                                            |
| `cargo test --locked -p openscl4-models -p openscl4-session -p openscl4-transport-mock -p openscl4-profiles -p openscq30-android -p openscq30-lib -p openscq30-cli -p openscq30-desktop`                                                                                                   | PASS: 2903 passed, 0 failed, 2 ignored (115 test binaries)      |
| `cargo test --locked -p openscl4-protocol --test conformance`                                                                                                                                                                                                                              | PASS: 1/1 (503 кадра)                                           |
| `python -B -m unittest discover -s scripts/tests`                                                                                                                                                                                                                                          | PASS: 283 теста (включая 7 новых `FinalA61StateTest`)           |
| `python -B scripts/model_parity_android.py --check`                                                                                                                                                                                                                                        | PASS A0: 0 blocking                                             |
| `python -B scripts/model_parity_android.py --check --strict`                                                                                                                                                                                                                               | PASS: `green in A6 strict mode`                                 |
| `python -B scripts/model_parity_surfaces.py --check`                                                                                                                                                                                                                                       | PASS; 3403/3403 (100 %)                                         |
| Gradle `:buildSrc:test`, `:app:generate-uniffi-bindings-debug-x86_64`, `:app:testX86_64DebugUnitTest`                                                                                                                                                                                      | PASS: buildSrc 4, app 657 (0 failed, 0 skipped), 16 Robolectric |
| ktlint 1.8.0 / Prettier 3.9.10                                                                                                                                                                                                                                                             | PASS                                                            |
| AVD Pixel_8_Pro x86_64 API 37, `:app:connectedX86_64DebugAndroidTest -Pandroid.testInstrumentationRunnerArguments.uiTimeoutMillis=60000`                                                                                                                                                   | PASS: 77/77 (после P3; см. ниже)                                |
| GitHub CI на итоговом SHA                                                                                                                                                                                                                                                                  | см. PR/Checks #478                                              |

Отрицательные проверки на копиях текущей матрицы остаются зелёными и падают
на испорченных копиях: `FinalA61StateTest` (пропуск строки, пустое/только
`source:` evidence, ложная `test:`-ссылка, неподтверждённая exception-маска),
`CurrentProgressTest`, `InvalidDocumentTest`, `TestEvidenceReferenceTest`,
`FixtureContractTest`, `HandoffContractTest`, а также `DriverTest` с
`--root`-копиями (exit 2 на структурных ошибках, exit 1 на открытых
capabilityGaps).

### Gradle, UniFFI, JVM/Robolectric и AVD

- JDK 25 (Android Studio JBR), Gradle 9.8.1.
  `./gradlew :buildSrc:test :app:generate-uniffi-bindings-debug-x86_64
:app:testX86_64DebugUnitTest` — BUILD SUCCESSFUL (15m08s). `:buildSrc:test` —
  4 теста; `testX86_64DebugUnitTest` — **657** тестов, 0 failed/errors/skipped,
  из них **16 Robolectric** (`ClosedModeSystemSurfacesRobolectricTest` 12,
  `ModularA3028A3029RobolectricTest` 1, `ModularA3951SubmodesRobolectricTest` 1,
  `MigratedRoomQuickPresetSlotTest` 2). JVM-тесты идут через сгенерированные
  Kotlin-привязки: `ModularA3028A3029AutoPowerOffTest` 2,
  `ModularA3909BatteryTest` 3, `A3931A3935GesturesEndToEndTest` 3,
  `ModularA3951SubmodesTest` 3, `ModularA3955ImmersiveTest` 4,
  `ModularSettingsWriterTest` 17. Сгенерированные UniFFI-биндинги
  `x86_64Debug` содержат `Setting.ActionSelect` (`actionSelect`).
- ktlint 1.8.0 на 16 изменённых `.kt/.kts` — PASS; Prettier 3.9.10 на
  `docs/model-parity-android.md` и `docs/evidence/431-android-parity.md` — PASS.
  `:app:assembleX86_64Debug` — BUILD SUCCESSFUL (1m29s).
- AVD: **Pixel_8_Pro, x86_64, API 37 (Android 17)**, один эмулятор. Первый
  полный прогон `:app:connectedX86_64DebugAndroidTest
-Pandroid.testInstrumentationRunnerArguments.uiTimeoutMillis=60000` — 74
  теста, 3 падения в новых instrumentation-тестах #468/#470: они ожидали все
  шесть gesture-строк на одной вкладке Controls и категорию `miscellaneous` в
  All settings, тогда как штатный экран показывает одну сторону на вкладке
  (left/right chip) и группирует `immersiveExperience` в `SoundEffects`
  («Sound and effects»). Ожидания тестов исправлены без ослабления проверок:
  обе стороны проверяются через chip, A3955 идёт через группу SoundEffects;
  функциональность не менялась. Повторный полный прогон — **74/74 PASS**
  (BUILD SUCCESSFUL 25m14s; 0 failures/errors/skipped; `ModularDeviceSettingsScreenUiTest`
  26, `ModularSystemSurfacesInstrumentedTest` 8, `SettingTest` 11,
  `SoundNavigationTest` 6, `NotificationTest` 3, `ModularDeviceScreenLifecycleTest`
  3, `ModularProfilesAndPresetsUiTest` 6, остальные — DeviceArt/DeviceList/
  ErrorHandling/SettingTest/migrations; см. лог `connected-full-final.log` вне
  репозитория). После прогона `adb emu kill`, `adb devices` — пусто,
  emulator-процесс завершился.

### P3-замечания независимых ревью PR #478 (закрыты)

Оба независимых ревью PR #478 (head `a9033783b1`) — **merge, P1/P2 нет**.
P3-замечания закрыты в новом коммите ветки (новый head — в PR/Checks #478):

1. **P3 standards — SendPacket / is_action.** `Setting::is_action()` теперь
   возвращает true и для `ActionSelect` (write-only ACK-only выбор без
   читаемого значения); из `captures_preset_field` убран лишний
   `mode().is_readable()`. Прежняя семантика восстановлена: write-only
   non-action настройки снова захватываются (`SettingId::SendPacket`,
   `Setting::ImportString`), а `ActionSelect` — нет. Регрессии:
   `lib/src/client/quick_presets.rs::tests::capturing_skips_actions_information_and_local_profile_operations`
   (SendPacket captured, ActionSelect not captured) и
   `lib/src/api/settings.rs::tests::action_select_is_an_action_and_an_import_string_is_not`.
   Прогнаны `openscq30-lib` (quick_presets/api), CLI, desktop, android;
   Desktop/CLI матрицы не менялись.
2. **P3 docs/comments.** Обновлены doc-комментарии
   `core/crates/models/src/driver_features.rs` (A3951 регистрирует `Custom`
   и `FullyTransparent`/`VocalMode`), `core/crates/models/src/driver.rs`
   (порядок sub-mode) и комментарий `.github/workflows/test-android.yml`
   (strict-гейт теперь обязательный зелёный шаг; `if: !cancelled()` оставлен
   для negative-тестов и не ослабляет гейт).
3. **P3 spec — Compose availability.** Добавлены инструментальные
   Compose-тесты штатного экрана (`ModularDeviceSettingsScreenUiTest`):
    - `a3028AutoPowerOffRowFollowsConfirmedCatalogAvailabilityInCompose`,
    - `a3029AutoPowerOffRowFollowsConfirmedCatalogAvailabilityInCompose`,
    - `a3951SubmodeRowsAndOptionsFollowTheAmbientModeInCompose`.
      A3028/A3029: 67B Available → All settings → Power → `autoPowerOff` с
      `60 minutes`; 60B absent → строка и Power-ссылка исчезают. A3951:
      NoiseCanceling ambient → `noiseCancelingMode` (Transport/Indoor/Outdoor/
      Custom) + `customNoiseCanceling`, `transparencyMode` скрыт; Transparency →
      `transparencyMode` (Fully Transparent/Vocal Mode), noise-строки скрыты;
      Normal → все три скрыты; UI-записи `Outdoor` и `FullyTransparent`
      проверены. Полный AVD-прогон после P3: **77/77 PASS** (0 failed/errors/
      skipped; `ModularDeviceSettingsScreenUiTest` 29), Pixel_8_Pro, x86_64,
      API 37 (Android 17); `adb emu kill`, `adb devices` пуст.
4. **EXC-011 / double-apply.** EXC-011 (Desktop/CLI A3951 submodes) остаётся
   технически устаревшим после #469; Desktop/CLI матрицы и surfaces не
   менялись, решение за владельцем Desktop/CLI. #471 по-прежнему содержит
   #465 и #466–#470 — #472 и модельные PR повторно не применять.

**Проверки после P3 (новый head — в PR/Checks #478):** `cargo fmt --all --check`
PASS; `cargo check --locked --workspace --all-targets` PASS; strict clippy по
затронутым пакетам PASS; `cargo test --locked ...` — **2903 passed, 0 failed,
2 ignored**; conformance 1/1 (503); `python -B -m unittest discover -s
scripts/tests` — 283 OK; `--check`, `--check --strict` exit 0;
`model_parity_surfaces.py --check` — 3403/3403; Gradle `:buildSrc:test`,
UniFFI bindgen, `:app:testX86_64DebugUnitTest` (657, 16 Robolectric),
`:app:assembleX86_64Debug` — PASS; ktlint/Prettier — PASS; полный AVD —
**77/77 PASS**; CI на новом SHA — 7/7 (см. PR/Checks #478).

### Исправления по независимому ревью Codex

Независимое ревью Codex PR #478 выявило P1 (неоднозначность пустого ACK
A3955/A3909), P2 (EOF после отправленной записи должен быть typed Unconfirmed),
P2 (не было end-to-end проверки через реальные сгенерированные Kotlin/UniFFI
привязки) и P3 (длины/маскирование A3955-фикстур, валидатор длин и
документация). Все находки закрыты в локальных ветках A/B/C/D и сведены в
проверенную функциональную интеграционную ревизию `c11adfc7f…` на ветке
`codex/android-471-a61-integration`; последующая A1-доработка области EOF
выполнена в `16430c9538490deeea59b005e3155107e89755ae` (RED-тесты —
`347b7a0c9`), а последующие test/docs-only коммиты проверяются PR CI на
финальном head (self-referential SHA здесь не заявляется).
База — `fded3733f7a78e7391fc37eff951bbdd5e823848`; проверенные вершины исполнителей:
A `6f5231b510114a67e5bad1d5c30292dd47aee9be`, B
`1c7be6c30a7b9587ca47231801fdfa117e41193b`, C
`dbf2d2c723e05ac88aef095600ad15d875f1c65e`. Rust/Session/Android-код меняли
A/B/C; D менял только fixture/validator/docs и свёл их коммиты. Счётчики матрицы
сохранены: **40 моделей, 194 verified, 1131 возможность, 0 gap, 82 resolved
capabilityGaps, 123 AEXC-001, OD-001**; `--check` A0, `--check --strict` и
`model_parity_surfaces.py --check` (3403/3403) — зелёные. Все новые `test:`-ссылки
в матрице разрешаются валидатором.

#### P1 — пустой ACK не подтверждает следующую запись (A3955 `12 81`, A3909 `02 81`)

- **Причина (RED).** Пустой ACK не несёт request id. После таймаута первой
  ACK-only записи на текущем соединении (`12 81` A3955 immersive, `02 81` A3909
  custom EQ) поздний ACK первого кадра мог быть принят как подтверждение
  следующей записи с тем же opcode — даже с другим значением. Старый
  `a_late_p40i_ack_is_ignored_and_the_next_queued_action_is_accepted_once`
  закреплял ложный контракт и был удалён. RED на базе:
  `ack_ambiguity::a_late_p40i_ack_does_not_confirm_the_next_different_action`
  получил `Ok(Accepted(...))` при ожидаемом
  `Err(CommandError::AcknowledgementAmbiguous { command: [18, 129] })`
  (`p1-red.txt`).
- **Исправление.** `a3909_eq_ack_ambiguous: bool` заменён на connection-scoped
  `ambiguous_ack_commands: Vec<[u8; 2]>`; при таймауте Ack-стадии для A3955
  immersive, A3909 EQ/A3909CustomPreset (общий `02 81`) opcode помечается
  неоднозначным. Поздний совпадающий ACK игнорируется для любой последующей
  записи с этим opcode; следующая ACK-only запись с этим opcode после обычного
  fresh pre-read отклоняется `CommandError::AcknowledgementAmbiguous` **до
  отправки кадра**. Live A3909 EQ по-прежнему отправляется и ждёт собственный
  deadline, factory preset читает read-back; несвязанные opcode работают, а
  новый сеанс/`Input::Opened` (включая internal reconnect) очищает набор.
- **Android/UI.** `CommandError::AcknowledgementAmbiguous` получил отдельный
  `ModularCommandFailure::AcknowledgementAmbiguous` (Rust bridge + UniFFI/Kotlin),
  отдельный `ModularPilotCommandFailure.AcknowledgementAmbiguous` и EN/RU
  сообщение «Not sent… Reconnect before writing again.» / «Не отправлено…
  Переподключитесь…», отличное от generic unconfirmed и не предлагающее
  автоматический retry.
- **Тесты.** `core/crates/session/tests/ack_ambiguity.rs` — 7 тестов:
  `a_late_p40i_ack_does_not_confirm_the_next_different_action`,
  `an_explicit_retry_after_a_lost_p40i_ack_is_refused_without_another_write`,
  `two_queued_p40i_actions_do_not_write_twice_and_the_queue_continues`,
  `an_unrelated_p40i_opcode_works_and_the_late_ack_changes_nothing`,
  `a_new_session_restores_p40i_immersive_acknowledgements`,
  `an_internal_reconnect_restores_p40i_immersive_acknowledgements`,
  `two_sequential_p40i_actions_with_their_own_acks_are_accepted_once`.
  `separate_identity_family.rs` — 6 A3909-тестов (1 новый
  `a_late_a3909_custom_preset_selection_ack_does_not_confirm_the_next_curve` и
  5 существующих, остающихся зелёными):
  `a_late_a3909_custom_eq_ack_does_not_confirm_the_next_curve`,
  `a_late_a3909_preset_ack_does_not_confirm_the_next_custom_curve`,
  `a_late_a3909_eq_ack_preserves_the_next_factory_preset_deadline`,
  `a_late_a3909_custom_preset_selection_ack_does_not_confirm_the_next_curve`,
  `a_new_session_accepts_a_custom_curve_after_an_ambiguous_ack`,
  `an_internal_reconnect_clears_the_a3909_acknowledgement_ambiguity`. Плюс
  `android/src/modular/tests.rs::an_ambiguous_acknowledgement_is_not_collapsed_into_unconfirmed`,
  `ModularPilotMappingTest.kt::acknowledgementAmbiguityIsADistinctTypedFailureWithItsOwnMessage`,
  `ClosedModeSystemSurfacesRobolectricTest.kt::theAmbiguousAcknowledgementMessageSaysNotSentAndDirectsReconnect`
  и e2e `lostAcknowledgementIsUnconfirmedAndItsLateFrameCannotConfirmOrResendTheNextAction`.
  Matrix refs добавлены в A3909 write-settings, A3955 write-settings и A3955
  capabilityGap `immersiveExperience`; временная ссылка A заменена полным
  набором реальных тестов.
- **GREEN (A, независимое подтверждение Spec-ревью).** `ack_ambiguity` 7/7;
  `a3947_a3955` 46/46; `separate_identity_family` A3909 12/12; полный
  `openscl4-session` — 872 passed, 0 failed; `cargo fmt --check` и session clippy
  `-D warnings` — PASS.

#### P2 / A1 — A3955: EOF после возможной отправки → typed Unconfirmed

- **Причина (RED).** Для A3955 Immersive Experience уже отправленный `12 81`
  при EOF (`TransportError::Disconnected`) до ACK возвращал голый `Disconnected`
  без доказательства возможной передачи; старые A3955-проверки принимали слабые
  альтернативы. RED-лог `p2-red.txt`: новый
  `eof_after_sent_immersive_write_is_unconfirmed_disconnected` на базе не получал
  `Err(CommandError::Unconfirmed(SessionError::Transport { stage: Receive, error: Disconnected }))`.
- **Исправление (B, затем сужено по A1).** `ActiveWrite::link_loss_keeps_unconfirmed`
  выражает явную политику на уровне операции: только A3955 Immersive Experience
  после возможной передачи (`may_have_written`) сохраняет
  `CommandError::Unconfirmed(failure)` при `TransportError::Disconnected`.
  `command_error_for` сначала возвращает исходный `Disconnected` для всех прочих
  операций; для не-Disconnected сбоев (`Closed`, `Io`, timeout) прежнее правило
  `may_have_written`/peer/aux сохраняется без изменений. При internal recovery
  `interrupted_commands` сохраняет typed-ошибку только для существующего
  частичного preset-контракта и A3955 Immersive Experience; peer, auxiliary и
  остальные pending-команды, включая очередные незапущенные, завершаются
  исходным `Disconnected`. ACK до EOF сохраняет `Accepted`, а соединение падает
  отдельно; автоматического повтора нет. Android отображает `Unconfirmed` в
  `ModularCommandFailure::ConfirmationInterrupted` с тем же точным cause.
- **A1 — исправление расширения области (Codex review).** Первоначальная версия B
  проверяла `may_have_written`/peer/aux раньше `Disconnected` для всего ядра и
  тем самым меняла публичный контракт A3951, A3954, A3909, D1301, multipoint,
  auxiliary writes, live EQ, power off, составных и read-back операций. Это
  закреплялось заменой ожиданий существующих тестов. Доработка `16430c95`
  восстанавливает исходный контракт остальных операций (состояние `a55485e47`,
  родителя EOF-коммита `dd023b13e`, плюс A3955-only политика) и не трогает
  защиту от позднего ACK, поколение
  соединения, очередь, отсутствие replay, Kotlin/UniFFI e2e и эталоны.
  **RED A1:** `a1-red-core.txt` — A3951 (`Unconfirmed(Disconnected)` вместо
  `Disconnected`), A3954 reconnect, A3909 custom EQ, peer pre/post transmit,
  A3116 power off, machine peer/aux; `a1-red-other.txt` — CLI D1301 partial,
  CLI pilot reconnect, Desktop pilot recovery и три Android catalog-теста.
- **Тесты A3955.** `core/crates/session/tests/a3955_interruption.rs` — 8 тестов:
  `eof_after_sent_immersive_write_is_unconfirmed_disconnected`,
  `exact_closed_disconnected_and_io_after_the_sent_write_are_preserved`,
  `eof_before_the_immersive_write_is_sent_stays_disconnected`,
  `eof_after_the_acknowledged_write_keeps_accepted_and_fails_only_the_connection`,
  `a_lost_ack_without_disconnect_is_unconfirmed_timeout_and_the_link_stays_ready`,
  `closing_the_session_while_awaiting_the_ack_is_unconfirmed_closed`,
  `internal_reconnect_keeps_the_sent_write_unconfirmed_and_drops_the_queued_command_without_replay`,
  `internal_reconnect_to_another_device_never_replays_or_confirms_the_old_write`;
  три Android RFCOMM-теста в `parity_a3955_tests.rs`; A3955 late-ACK тесты и
  Kotlin e2e остаются зелёными. Старые слабые OR в A3955-тестах заменены точными
  `ConfirmationInterrupted` cause; утверждения «не Applied, без повтора,
  подтверждённый снимок сохранён» сохранены.
- **Тесты A1 (остальные модели и общие границы).** `a3951_submodes.rs` —
  `a3951_link_loss_before_the_fresh_read_back_is_disconnected` (обрыв после ACK
  во время контрольного чтения); `reconnect.rs` — исходные A3954 internal/external
  reconnect-ожидания и новый
  `a_completed_mode_write_stays_applied_when_the_link_later_fails`;
  `separate_identity_family.rs` — `an_a3909_custom_curve_eof_after_send_keeps_the_original_disconnected_contract`,
  `an_a3909_live_curve_eof_after_send_does_not_publish_or_replay` и прежние
  ambiguous-ACK тесты; `a3062_parity.rs` —
  `a_peer_action_interrupted_before_its_frame_is_disconnected` и
  `a_peer_action_eof_after_its_frame_is_disconnected`; `a3116.rs` —
  `a_power_off_eof_after_send_keeps_the_original_disconnected_contract`;
  `machine.rs` —
  `a_disconnected_terminal_failure_keeps_peer_and_aux_on_the_original_contract`,
  `internal_recovery_clears_peer_and_aux_without_overriding_their_disconnected_contract`.
  Восстановлены ожидания `catalog_tests.rs`
  (`a_sleep_audio_action_failure_after_the_enable_flag_is_a_partial_outcome`,
  `a_link_lost_after_the_write_frame_is_disconnected_and_keeps_the_last_confirmed_state`,
  `an_interrupted_ldac_write_is_not_repeated_after_fresh_synchronization`),
  `a3951_submodes.rs`, `reconnect.rs`, `cli/src/session/execute.rs`,
  `cli/tests/pilot_a3954/disconnect.rs`, `desktop/src/pilot/tests.rs`; ссылки
  матрицы возвращены к исходным именам. Reset-тест `a_reset_ack_then_closed...`
  покрывает уже другой случай (ACK получен, затем read-back send `Closed`) и
  сохранён с точным `ConfirmationInterrupted`.
- **GREEN.** Полный `openscl4-session` — **888 passed, 0 failed** (включая 8
  A3955 interruption, A3909 custom/live, peer pre/post, power off, machine
  recovery); `parity_a3955_tests` — 10 passed; Android catalog — 71 passed;
  CLI/Desktop regression-тесты — PASS; полный итоговый Rust-прогон и CI — в
  отчёте PR #478.

#### P2 — Kotlin → UniFFI → Rust bridge end-to-end

- **Причина.** Не было e2e-доказательства через реальные сгенерированные
  UniFFI-привязки: Rust-мост проверялся in-process, а `AcknowledgementAmbiguous`
  не имел отдельного Kotlin-типа/сообщения.
- **Исправление.** Новый `android/app/src/test/java/com/oppzippy/openscq30/features/modular/A3955ImmersiveExperienceEndToEndTest.kt`
  открывает виртуальный A3955/A3947 через `ModularSessionService.openReal` и
  сгенерированные привязки; скриптованный platform RFCOMM-connector воспроизводит
  устройство из закоммиченных masked frame/literals, без production-парсера.
  Покрыты: `ActionSelect` без значения, литеральные `12 81` тела 00/01/02 в
  11-байтных кадрах и `Accepted`, invalid value до кадра, потерянный ACK
  (`ConfirmationInterrupted(Timeout Receive)`), поздний ACK того же/другого
  значения → `AcknowledgementAmbiguous`, EOF после отправки
  (`ConfirmationInterrupted(Transport Receive Disconnected)`) и reconnect,
  проекции widget/notification без вымышленного значения, отсутствие действия у
  A3947. Добавлены typed `AcknowledgementAmbiguous` в bridge/Kotlin, EN/RU
  строки и mapping/UI-тесты.
- **5 Kotlin E2E тестов:**
  `a3955CatalogAndThreeExplicitActionsCrossTheGeneratedBindings`,
  `lostAcknowledgementIsUnconfirmedAndItsLateFrameCannotConfirmOrResendTheNextAction`,
  `invalidActionValueIsRejectedBeforeAnyFrame`,
  `endOfStreamAfterSendIsConfirmationInterruptedAndReconnectRestoresWrites`,
  `a3947CatalogDoesNotOfferImmersiveExperience`.
- **GREEN (C, Gradle x86_64Debug).** `A3955ImmersiveExperienceEndToEndTest` —
  **5/5**; `ModularPilotMappingTest` — **13/13**; все `features.modular.*` unit —
  **185/185**; `testX86_64DebugUnitTestRobolectric` — **17/17**; cargo
  `openscq30-android` — **217/217**; `compileX86_64DebugAndroidTestKotlin` —
  success; UniFFI bindgen и ktlint/fmt — PASS. В raw Windows checkout с CRLF
  `parity_tests::all_forty_models...` падает на CRLF-vs-LF тексте фикстуры; после
  нормализации рабочей копии (без committed-изменения) 217/217. Физический
  эмулятор/instrumentation в этой части не запускались; аппаратная приёмка не
  заявляется.

#### P3 — фикстуры A3955, длины тел, валидатор и документация

1. **A3955: тело, кадр и происхождение.** Все четыре записи
   (`ack-disabled`, `ack-gaming`, `ack-movie`, `unconfirmed-movie`) теперь имеют
   `state.lengthBytes: 155` и
   `state.bytesReference: core/data/a3955-pilot-state.bin`; `variant` прямо
   различает 155-байтное тело и 165-байтный полный кадр `01 01`. `origin`
   указывает legacy-источник state `a3955.rs::with_packet_from_firmware_1_6_1`
   на ревизии `1791f1518581271f95247272c05903b50df616b0`, модель A3955, прошивку
   `01.61` на обоих наушниках, `kind: legacy_reference` и отдельно
   legacy-builder `set_immersive_experience` для команды `12 81`; ссылка на
   state-тест добавлена в `provenance.basis`. `masking` описывает замену
   реального serial в теле по offsets 16–31 на синтетическое model-prefixed
   значение из `core/data/README.md`, пересчёт checksum и отсутствие реальных
   serial/MAC/peer-идентификаторов. Для исходящей записи зафиксировано: тело
   `12 81` — **1 байт**, полный кадр — **11 байт** (5-байтный заголовок,
   2-байтная команда, 2-байтное поле длины `0B 00`, 1-байтное тело, 1-байтная
   контрольная сумма); синтетический ACK относится только к ACK-only контракту
   `Accepted`/`Unconfirmed` и не выдаётся за аппаратный результат.
2. **Аудит остальных 55 записей.** Всего 59 записей (21 `legacy_reference`,
   38 `reconstruction`); длины тел и происхождение сверены с oracle:

    | Модели       | Записей | `lengthBytes` (тело)   | Полный кадр / независимый источник                                                                                                                                                                                                      |
    | ------------ | ------: | ---------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
    | A3028, A3029 |       7 | 67 × 4, 60 × 2, 70 × 1 | 60/67-байтные тела: 70/77-байтные кадры в `core/data/a3028-a3029-mode-reference.json` и legacy-тесте issue 141; 70-байтное тело — raw body legacy-теста flathub issue 34; синтетический serial в offsets 44–59 и пересчитанный checksum |
    | A3909        |       8 | 36                     | `core/data/a3909-state.bin`: 46-байтный полный `01 01` кадр; 8 записей получили `state.bytesReference`, captured state сохраняет 36-байтное тело, identity serial синтетический                                                         |
    | A3931, A3935 |      36 | 44                     | `core/data/a3931-a3935-state-reference.json`: `stateLength: 44` и 54-байтный полный кадр `inbound.state`; disabled — legacy reference, enabled/mixed — явные реконструкции с синтетическими флагами, faker MAC/серийник не публикуются  |
    | A3951        |       4 | 84                     | `core/data/a3951-state.bin`: 94-байтный полный `01 01` кадр; реконструкции патчат offsets 77–80 производного layout, физического захвата нет                                                                                            |
    | A3955        |       4 | 155                    | `core/data/a3955-pilot-state.bin`: 165-байтный полный `01 01` кадр; masked legacy test vector, не новый hardware capture                                                                                                                |

    Для A3028/A3029 `masking` уточнён: 16-байтный serial в offsets 44–59 заменён
    синтетическим model-prefixed значением из `core/data/README.md`, checksum
    пересчитан, MAC/исходные идентификаторы не публикуются. `unknownOrAbsent`,
    `evidenceBoundary` и `kind` остальных записей подтверждают границу
    legacy/reconstruction и не заявляют новый аппаратный захват.

3. **Валидатор длин и бинарных oracle.** В
   `scripts/model_parity_android_contract.py` добавлены `_decode_state_frame` и
   `_validate_bytes_reference`: для `state.bytesReference` проверяются
   repository-relative путь из pinned BASE allowlist (`core/data/*.bin`),
   заголовок `09 FF 00 00 01`, команда `01 01`, поле полной длины кадра,
   аддитивная контрольная сумма и точное равенство декодированной длины тела
   значению `state.lengthBytes`. Для A3909/A3951/A3955 наличие правильного
   `bytesReference` обязательно. Неверная ссылка, не-state кадр, повреждённый
   checksum или неверная длина отклоняются; oracle-байты не подгоняются.
4. **TDD и автоматические negative-тесты.** В `FixtureContractTest` добавлены
   `test_committed_binary_backed_fixture_lengths_match_decoded_frames`,
   `test_a_deliberately_wrong_fixture_length_fails_validation_on_a_copy`,
   `test_a3955_fixtures_use_body_length_and_explicit_masking_provenance` и
   `test_binary_oracle_validation_rejects_bad_references_and_frames`.
   Отрицательный тест портит копию реестра: A3955 `ack-disabled` получает
   `lengthBytes: 165` вместо 155, остальные 15 бинарно-подкреплённых записей —
   неверную длину; каждая ошибка содержит id и сообщение о несовпадении длины
   тела, а исходный реестр остаётся валидным. RED: `155 != 165`, отсутствовал
   `_decode_state_frame`, не было 16 `bytesReference`; GREEN — 17 тестов
   `FixtureContractTest`, полный Python suite 287 OK.
5. **Документация.** `core/data/README.md` различает полные `01 01` кадры
   169/165 байт и тела 159/155 байт, объясняет поле длины кадра и trailing bytes,
   фиксирует masked legacy-derived происхождение без заявления нового hardware
   capture, описывает 11-байтный полный кадр `12 81` при 1-байтном теле и
   ACK/EOF-контракт A3955/A3909; для таблицы separate-identity отмечено, что
   колонка `Length` — размер файла/кадра, а тело на 10 байт меньше. В
   `docs/model-parity-android.md` обновлены формат `state.lengthBytes` /
   `bytesReference`, требования к `origin`/`masking`, правило декодирования
   бинарных oracle, negative-тесты и итоговая сводка ACK/EOF/Kotlin e2e.

#### Границы, ограничения и сознательно не изменённое

- **Не hardware.** Все проверки — виртуальные/скриптованные (mock transport,
  `AndroidRfcommLink` queue, generated bindings); физического захвата, реального
  RFCOMM-устройства или эмулятора в этой части нет. `3955TEST…`/`3947TEST…` —
  синтетические значения, не реальные serial.
- **Вне scope: ResetButtons (`04 82`) и PowerOff (`01 85`) ACK ambiguity.**
  `leaves_ambiguous_ack` намеренно не расширялся на эти команды. ResetButtons
  подтверждается ACK (`confirms_with_ack`) и не входит в `leaves_ambiguous_ack`;
  PowerOff (только A3116, `is_action`) при таймауте возвращает
  `PowerOffUnconfirmed` без пометки ambiguity. Поздний пустой ACK от прежнего
  таймаута теоретически всё ещё может быть принят следующей такой же командой.
  Это не исправлялось; нужны отдельное решение/тесты.
- **Слабая A3028 OR-проверка не усилена.** В
  `android/src/modular/parity_a3028_a3029_tests.rs` тест потери подтверждения
  A3028/A3029 всё ещё принимает
  `ModularCommandFailure::Disconnected | ConfirmationInterrupted` вместо точного
  cause; это вне P1–P3 и не менялось (фактический результат после P2-фикса —
  `ConfirmationInterrupted`).
- **Ревизия и финальные коммиты.** Проверенная функциональная интеграционная
  ревизия с A1-доработкой — `16430c9538490deeea59b005e3155107e89755ae` на ветке
  `codex/android-471-a61-integration`; последующие test/docs-only коммиты
  проверяются PR CI на финальном head (self-referential SHA не заявляется).
  Аппаратная приёмка #276 не запускалась.

**Проверки D:** `python -B -m unittest
scripts.tests.test_model_parity_android.FixtureContractTest` — **17 OK**;
`python -B -m unittest discover -s scripts/tests` — **287 OK**;
`python -B scripts/model_parity_android.py --check` — PASS A0; `--check
--strict` — PASS strict; `python -B scripts/model_parity_surfaces.py --check` —
PASS 3403/3403; `prettier@3.9.10 --check` по изменённым Markdown — PASS;
`python -B -m py_compile` изменённых Python-файлов — PASS.
