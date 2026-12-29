# R2. Начальное состояние `DeviceState`

**База:** `8f3f72d13cf9fc14f3fce49e87067d5683e16fbc` (`origin/master`, после R1b #408).
**Ветка:** `codex/r2-empty`, worktree `D:\OpenSCL4-wt\r2-empty`.
**Объём:** только `core/crates/models/src` и этот документ. Публичные поля, `Default`,
сериализация, эталоны, golden-кадры, parity-матрица и `docs/dedup-baseline.md` не менялись.

## 1. Что объединено

Проверены все 27 мест сборки `DeviceState`: 23 модельных файла (`decode_state` семейств и
`a3004`…`d1301`) плюс `driver.rs` (A3954), `dual.rs`, `dual_with_peers.rs` и
`separate_identity.rs`. До изменения каждый литерал перечислял все 47 полей структуры,
в том числе 888 полей со значением `None` или `SettingsSnapshot::default()`.

В `device_state.rs` добавлен внутренний `pub(crate) fn DeviceState::empty(model: ModelDriver) -> Self`:
он задаёт только `model`, пустые `BatteryLevels`, `None` во всех необязательных полях и
`SettingsSnapshot::default()`. Публичным API он не является; `DeviceState` по-прежнему не
реализует `Default`, его поля и derives не менялись.

В каждом из 27 литералов:

- удалены только строки полей, чьё значение было буквально `None` или
  `SettingsSnapshot::default()` / `crate::SettingsSnapshot::default()` (888 строк);
- добавлено `..DeviceState::empty(<model>)` (27 строк; в `driver.rs` — `empty(self)`);
- `model` и `battery` остались явными; у `BatteryLevels` сохранена вся раскладка
  `device`/`left`/`right`/`case` с её `Some`/`None`.

Итого в 27 файлах: −888 строк полей, +27 строк обновления структуры (net −861);
после удаления `settings: SettingsSnapshot::default()` в 13 файлах убран ставший
неиспользуемым импорт `SettingsSnapshot` (19/21 строк изменены `cargo fix`/`rustfmt`).
В `device_state.rs` добавлены сам `empty` и два unit-теста (178 строк). Общий
`git diff --stat` по коду: 28 файлов, +224 / −909.

### Что осталось явным

В 27 литералах сохранились 381 явное поле (47 × 27 − 888). Кроме `model` и `battery`,
это все реально сообщаемые значения, включая `Some(false)`, нули (`Some(0)`, нулевые
байты/кривые), `Some(...)` любого вида, непустые `SettingsSnapshot { ... }` с их
собственным `..SettingsSnapshot::default()`, раскладки байтов и `DeviceState` в
encode/decode. Выражения декодирования (`decode_flag`, `optional_bool`, `match` с
ветвью `_ => None`, `equalizer_setting` и маркер отсутствующего блока) не менялись:
неизвестный байт по-прежнему даёт `None`, а не «выключено», и отсутствующий блок
не смешивается с присутствующим пустым/нулевым.

| Файл                   | Убрано `None`/default | Осталось явно                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| ---------------------- | --------------------: | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `a3004.rs`             |                    39 | `model`, `battery`, `battery_charging`, `sound_mode`, `sound_mode_controls`, `equalizer`, `equalizer_left`, `firmware_device`                                                                                                                                                                                                                                                                                                                        |
| `a3005.rs`             |                    39 | `model`, `battery`, `battery_charging`, `equalizer`, `equalizer_left`, `auto_power_off`, `dual_connections`, `firmware_device`                                                                                                                                                                                                                                                                                                                       |
| `a3027.rs`             |                    38 | `model`, `battery`, `battery_charging`, `sound_mode`, `sound_mode_controls`, `equalizer`, `equalizer_left`, `wearing_detection`, `firmware_device`                                                                                                                                                                                                                                                                                                   |
| `a3028.rs`             |                    38 | `model`, `battery`, `battery_charging`, `sound_mode`, `sound_mode_controls`, `equalizer`, `equalizer_left`, `auto_power_off`, `firmware_device`                                                                                                                                                                                                                                                                                                      |
| `a3031.rs`             |                    32 | `model`, `battery`, `battery_charging_left`, `battery_charging_right`, `sound_mode`, `sound_mode_controls`, `equalizer`, `equalizer_left`, `equalizer_right`, `tws_connected`, `host_device`, `buttons`, `touch_tone`, `side_tone`, `auto_power_off`                                                                                                                                                                                                 |
| `a3033.rs`             |                    40 | `model`, `battery`, `battery_charging`, `equalizer`, `equalizer_left`, `wearing_detection`, `firmware_device`                                                                                                                                                                                                                                                                                                                                        |
| `a3035.rs`             |                    38 | `model`, `battery`, `sound_mode`, `sound_mode_controls`, `equalizer`, `equalizer_left`, `auto_power_off`, `firmware_device`, `settings`                                                                                                                                                                                                                                                                                                              |
| `a3040.rs`             |                    38 | `model`, `battery`, `sound_mode`, `sound_mode_controls`, `equalizer`, `equalizer_left`, `auto_power_off`, `firmware_device`, `settings`                                                                                                                                                                                                                                                                                                              |
| `a3062.rs`             |                    36 | `model`, `battery`, `battery_charging`, `sound_mode`, `sound_mode_controls`, `equalizer`, `equalizer_left`, `side_tone`, `auto_power_off`, `firmware_device`, `settings`                                                                                                                                                                                                                                                                             |
| `a3116.rs`             |                    39 | `model`, `battery`, `battery_charging`, `volume`, `equalizer`, `equalizer_left`, `auto_power_off`, `firmware_device`                                                                                                                                                                                                                                                                                                                                 |
| `a3931.rs`             |                    33 | `model`, `battery`, `battery_charging_left`, `battery_charging_right`, `sound_mode`, `sound_mode_controls`, `equalizer`, `equalizer_left`, `equalizer_right`, `tws_connected`, `host_device`, `buttons`, `touch_tone`, `auto_power_off`                                                                                                                                                                                                              |
| `a3933.rs`             |                    29 | `model`, `battery`, `battery_charging_left`, `battery_charging_right`, `sound_mode`, `sound_mode_controls`, `equalizer`, `equalizer_left`, `equalizer_right`, `tws_connected`, `host_device`, `buttons`, `touch_tone`, `ambient_sound_mode_cycle`, `gaming_mode`, `wearing_detection`, `firmware_left`, `firmware_right`                                                                                                                             |
| `a3944.rs`             |                    36 | `model`, `battery_charging_left`, `battery_charging_right`, `battery`, `equalizer`, `equalizer_left`, `tws_connected`, `family_buttons`, `touch_tone`, `firmware_left`, `firmware_right`                                                                                                                                                                                                                                                             |
| `a3945.rs`             |                    32 | `model`, `battery_charging_left`, `battery_charging_right`, `battery`, `equalizer`, `equalizer_left`, `equalizer_right`, `tws_connected`, `host_device`, `family_buttons`, `touch_tone`, `wearing_detection`, `gaming_mode`, `firmware_left`, `firmware_right`                                                                                                                                                                                       |
| `a3947.rs`             |                    26 | `model`, `battery`, `battery_charging_left`, `battery_charging_right`, `sound_mode`, `equalizer`, `equalizer_left`, `equalizer_right`, `tws_connected`, `host_device`, `family_buttons`, `touch_tone`, `gaming_mode`, `auto_power_off`, `sound_leak_compensation`, `surround_sound`, `touch_lock`, `extended_sound_modes`, `firmware_left`, `firmware_right`, `settings`                                                                             |
| `a3948.rs`             |                    35 | `model`, `battery_charging_left`, `battery_charging_right`, `battery`, `equalizer`, `equalizer_left`, `tws_connected`, `host_device`, `family_buttons`, `touch_tone`, `firmware_left`, `firmware_right`                                                                                                                                                                                                                                              |
| `a3949.rs`             |                    34 | `model`, `battery`, `battery_charging_left`, `battery_charging_right`, `equalizer`, `equalizer_left`, `tws_connected`, `host_device`, `buttons`, `touch_tone`, `gaming_mode`, `firmware_left`, `firmware_right`                                                                                                                                                                                                                                      |
| `a3953.rs`             |                    27 | `model`, `battery`, `battery_charging_left`, `battery_charging_right`, `sound_mode`, `sound_mode_controls`, `equalizer`, `equalizer_left`, `equalizer_right`, `tws_connected`, `host_device`, `family_buttons`, `auto_power_off`, `spatial_audio`, `press_sensitivity`, `wearing_detection`, `dual_connections`, `firmware_left`, `firmware_right`, `settings`                                                                                       |
| `a3955.rs`             |                    27 | `model`, `battery`, `battery_charging_left`, `battery_charging_right`, `sound_mode`, `equalizer`, `equalizer_left`, `equalizer_right`, `tws_connected`, `host_device`, `family_buttons`, `touch_tone`, `ambient_sound_mode_cycle`, `auto_power_off`, `dual_connections`, `extended_sound_modes`, `anc_personalized_to_ear_canal`, `firmware_left`, `firmware_right`, `settings`                                                                      |
| `a3957.rs`             |                    26 | `model`, `battery`, `battery_charging_left`, `battery_charging_right`, `sound_mode`, `sound_mode_controls`, `equalizer`, `equalizer_left`, `equalizer_right`, `tws_connected`, `host_device`, `family_buttons`, `touch_tone`, `gaming_mode`, `auto_power_off`, `sound_leak_compensation`, `wearing_detection`, `dual_connections`, `firmware_left`, `firmware_right`, `settings`                                                                     |
| `a3959.rs`             |                    27 | `model`, `battery_charging_left`, `battery_charging_right`, `battery`, `sound_mode`, `sound_mode_controls`, `equalizer`, `equalizer_left`, `tws_connected`, `host_device`, `family_buttons`, `touch_tone`, `ambient_sound_mode_cycle`, `dual_connections`, `gaming_mode`, `auto_power_off`, `surround_sound`, `firmware_left`, `firmware_right`, `settings`                                                                                          |
| `d1202.rs`             |                    27 | `model`, `battery`, `battery_charging_left`, `battery_charging_right`, `sound_mode`, `sound_mode_controls`, `equalizer`, `equalizer_left`, `equalizer_right`, `tws_connected`, `host_device`, `family_buttons`, `touch_tone`, `auto_power_off`, `spatial_audio`, `ldac`, `dual_connections`, `firmware_left`, `firmware_right`, `settings`                                                                                                           |
| `d1301.rs`             |                    35 | `model`, `battery`, `tws_connected`, `host_device`, `family_buttons`, `listening_mode`, `default_listening_mode`, `noise_canceling`, `sleep_audio`, `firmware_left`, `firmware_right`, `settings`                                                                                                                                                                                                                                                    |
| `driver.rs`            |                    22 | `model`, `battery`, `battery_charging_left`, `battery_charging_right`, `sound_mode`, `sound_mode_controls`, `equalizer`, `equalizer_left`, `equalizer_right`, `tws_connected`, `host_device`, `family_buttons`, `auto_power_off`, `case_features`, `spatial_audio`, `sound_leak_compensation`, `case_language`, `easy_chat`, `air_pressure`, `wearing_detection`, `dual_connections`, `firmware_left`, `firmware_right`, `firmware_case`, `settings` |
| `dual.rs`              |                    25 | `model`, `battery`, `sound_mode`, `sound_mode_controls`, `equalizer`, `equalizer_left`, `equalizer_right`, `tws_connected`, `host_device`, `touch_tone`, `tws_status`, `dual_buttons`, `ambient_sound_mode_cycle`, `gaming_mode`, `auto_power_off`, `battery_charging_left`, `battery_charging_right`, `wearing_detection`, `dual_connections`, `settings`, `firmware_left`, `firmware_right`                                                        |
| `dual_with_peers.rs`   |                    35 | `model`, `battery`, `equalizer`, `equalizer_left`, `equalizer_right`, `tws_connected`, `host_device`, `gaming_mode`, `auto_power_off`, `firmware_left`, `firmware_right`, `paired`                                                                                                                                                                                                                                                                   |
| `separate_identity.rs` |                    35 | `model`, `battery`, `battery_charging_left`, `battery_charging_right`, `sound_mode`, `sound_mode_controls`, `equalizer`, `equalizer_left`, `equalizer_right`, `tws_connected`, `host_device`, `buttons`                                                                                                                                                                                                                                              |

Вложенные литералы `BatteryLevels` и непустые `SettingsSnapshot { ... }` не
превращались в `..DeviceState::empty(...)`: их поля, включая явные `None`/дефолты,
остались как были. Комментарий P40i об отсутствующем `gaming_mode` перенесён к
`..DeviceState::empty(ModelDriver::A3955)`.

## 2. Почему результаты те же

- Полные состояния всех 40 зарегистрированных моделей и исходящие кадры их загрузки
  сняты до и после изменения временным тестом в `openscl4-session` (не входит в
  коммит): для каждого `ModelDriver` из `registry::DRIVERS` открывался его виртуальный
  транспорт (для D1202/D1202C — с `D1202_SERVICE_ID`/`D1202C_SERVICE_ID`), в
  `SessionView::connection == Ready(state)` печатались `DeviceState` целиком (Debug,
  все поля, включая `sound_mode_controls`) и все записанные исходящие кадры. Файлы до
  и после побайтово совпали: 202 608 байт, 40 секций, SHA-256
  `6A9CB2FD60E2A1401CE2C1B250485C213A1B6A872F079FED0EDE3C901C971CC3`.
- В этих 40 снимках до и после одинаковы все явные значения: 123 вхождения
  `Some(false)` и 25 вхождений `Some(0)` (не считая кадров) присутствуют в обоих
  файлах; ни одно не стало `None`.
- `python scripts/model_parity_surfaces.py --report` до и после дал идентичный вывод
  (SHA-256 `DADB9C2199474263E4B40B6BC7F83EFF2BB4724ED9A949094A076E8A57119F41`),
  `--check` — `green`. Матрица, исключения и upstream-эталоны не редактировались.
- Golden-кадры и эталонные фикстуры `core/data` не менялись (`git diff --name-only`:
  только 27 модельных файлов + `device_state.rs` + этот документ); golden-наборы
  session/models входят в прогнанный гейт и зелёные.
- Тела decode/write-функций, кроме перечисления полей литерала, не тронуты; байтовые
  раскладки, `Some(...)`, unknown-ветви и условия подтверждения остались прежними.

## 3. Тесты

Добавлены два unit-теста в `core/crates/models/src/device_state.rs::tests`:

- `empty_sets_only_the_model_and_leaves_every_report_absent` — для всех 40 драйверов
  сравнивает `DeviceState::empty(model)` с явно выписанной структурой из 47 полей:
  `model` задан, `battery` пустая, все `Option`-поля `None`, `settings` равен
  `SettingsSnapshot::default()`, `paired` — `None`.
- `explicit_false_and_zero_values_stay_apart_from_the_empty_baseline` — через
  `..DeviceState::empty(...)` задаёт `Some(false)`, `Some(0)` (battery/volume/кривая с
  нулевыми байтами), `preset_id: 0`, `Some(EqualizerSetting { ... })` при `None` в
  baseline, флаги `SettingsSnapshot`; проверяет сохранение каждого значений и
  `explicit != empty` (включая различие отсутствующей кривой и присутствующей нулевой).

Существующие тесты конкретных семейств по-прежнему проверяют явные `Some(false)` и
нулевые поля на декодированных эталонах; их ожидания не менялись.

## 4. Метрики

Снято `python scripts/dedup_metrics.py --over 1500` на базе и после изменения.

| Показатель                       | База       | После      | Δ    |
| -------------------------------- | ---------- | ---------- | ---- |
| product-строк всего              | 104 967    | 104 167    | −800 |
| product-строк `core/crates`      | 31 080     | 30 280     | −800 |
| physical-строк всего             | 206 939    | 206 254    | −685 |
| physical-строк `core/crates`     | 97 116     | 96 431     | −685 |
| source / product / test файлы    | 711/639/72 | 711/639/72 | 0    |
| product-файлов больше 1500 строк | 0          | 0          | 0    |

`docs/dedup-baseline.md` не менялся; его обновляет lead.

## 5. Гейт

| Команда                                                                                                                                        | Результат                                                              |
| ---------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------- |
| `cargo test --locked -p openscl4-models -p openscl4-session -p openscl4-transport-mock`                                                        | OK: 63 цели, 1445 passed, 0 failed (на базе 1443; +2 новых unit-теста) |
| `cargo test --locked -p openscl4-models --no-default-features`                                                                                 | OK: 21 цель, 590 passed, 0 failed (на базе 588; +2 новых unit-теста)   |
| `cargo test --locked -p openscl4-protocol --test conformance`                                                                                  | OK: 1 passed, 0 failed                                                 |
| `cargo test --locked -p openscl4-diagnostics`                                                                                                  | OK: 37 passed, 0 failed                                                |
| `cargo clippy --locked -p openscl4-models -p openscl4-session -p openscl4-transport-mock -p openscl4-diagnostics --all-targets -- -D warnings` | OK, предупреждений нет                                                 |
| `cargo fmt --all --check`                                                                                                                      | OK                                                                     |
| `python -m unittest discover -s scripts/tests`                                                                                                 | OK: 113 тестов                                                         |
| `python scripts/model_parity_surfaces.py --report`                                                                                             | до и после идентичен (SHA-256 выше)                                    |
| `python scripts/model_parity_surfaces.py --check`                                                                                              | `model parity surface gate: green`                                     |
| `cargo build --locked -p openscq30-desktop --bin openscl4`                                                                                     | OK                                                                     |

Непройденных проверок нет. Логи гейта и снимки лежат вне репозитория в
`D:\OpenSCL4-target\r2-empty`.

## 6. Риски и границы

- Поведение не менялось: единственное изменение product-кода — способ записи
  начального состояния в 27 декодерах и общий внутренний baseline. Это подтверждено
  идентичными полными снимками 40 моделей с кадрами, тестами семейств и полным гейтом;
  отдельного аппаратного прогона не было.
- `DeviceState::empty` — `pub(crate)`, не публичный API. Поля структуры, derives,
  `SettingsSnapshot::default()` и существующие `decode`/`encode` не менялись;
  `DeviceState` не получил `Default` и сериализацию.
- Список полей в `empty` теперь придётся обновлять при добавлении поля в
  `DeviceState`: компилятор потребует этого в конструкторе. Если новое поле имеет
  непустой смысл по умолчанию, его нельзя прятать в `empty` — это правило записано в
  doc-комментарии помощника.
- Вложенные `SettingsSnapshot` и `BatteryLevels` оставлены явными (включая их
  собственные `None` и `..SettingsSnapshot::default()`), чтобы не менять смысл и
  границы R2; их дополнительные дубли не входят в эту работу.
- Вне объёма: `docs/dedup-baseline.md`, golden-фикстуры, parity-матрица, legacy-код в
  `lib/` и изменения других семейств задач.
