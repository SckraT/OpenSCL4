# Приёмка паритета 40 моделей в модульном ядре 1.2.x

Ревизия: `6835c0cc6d8052b399aac01b84c3dbff2eae77bb` (`master`, merge PR #238 после #237).
Дата: 2026-12-02. Задача: [#203](https://github.com/SckraT/OpenSCL4/issues/203) · методика: [#183](https://github.com/SckraT/OpenSCL4/issues/183) · контракт сессии: [#137](https://github.com/SckraT/OpenSCL4/issues/137).
Матрица: [model-parity-1.2.json](model-parity-1.2.json) · [model-parity-1.2.md](model-parity-1.2.md).

## Итог

- 40 из 40 публичных `DeviceModel` сопоставлены с действующими legacy-драйверами, парсетами состояния,
  запросами подключения, модулями настроек и демонабором; список реестра сошёлся с матрицей.
- На одной ревизии прошли: корпус **503** исходящих кадров, модельные и семейные тесты, виртуальные
  CLI-пилоты (18 целей), диагностика с маскированием, миграция профилей; Windows и Linux CI.
- Аппаратных прогонов в этой волне не было: новые записи подтверждены эталонами действующих драйверов и
  виртуальным транспортом. Аппаратные захваты, уже записанные в `core/data`, помечены отдельно.

## 1. Реестр и матрица

`scripts/tests/test_model_parity.py::test_every_public_model_resolves_its_operations` сравнивает множество
кодов из `pub enum DeviceModel` (`lib/src/devices/device_model.rs`) с `models[]` матрицы: 40 кодов, без
дублей. Демонстрационная модель в публичный реестр не входит и проверяется отдельными тестами.

Матрица на этой ревизии: 40 моделей, **456** записей `coreCoverage` (у каждой модели ≥1), 178
`operationVariants` (**0** `parityPending`), 103 `moduleOperations` (83 `confirmedReadBack`, 11
`confirmedState`, 2 `acceptedAck`, **7** `parityPending` с явной причиной). Словарь `result` проверяется
`scripts/tests/test_parity_vocabulary.py`; происхождение эталонов — `core/data/README.md`.

## 2. Доказательная база

| Вид доказательства | Записей | Смысл                                                                      |
| ------------------ | ------: | -------------------------------------------------------------------------- |
| `captureReplay`    |      19 | воспроизведение аппаратного захвата (A3004, A3005, A3062, A3949, A3954)    |
| `protocolFixture`  |     272 | синтетический кадр/патч по документированному формату, отмечен как derived |
| `legacyFixture`    |     125 | эталон, выведенный из legacy-теста/сборщика                                |
| `legacy`           |      19 | протокол действующего драйвера без отдельного кадра                        |
| `acknowledgement`  |      10 | действие принимается только по фактическому ACK                            |

Для каждой записи в матрице указаны источник (legacy-путь или `core/data`) и тест, который её
подтверждает. Где аппаратного after-write ответа нет, это записано в `missing` (derived protocol fixture,
нет записанного послезаписного захвата); такие результаты не выдаются за аппаратные.

Аппаратные захваты, использованные как эталоны, — состояния из `core/data/*.bin` и reference-файлов
(`core/data/README.md#provenance`); новых аппаратных прогонов в этой волне нет.
Прошивки, записанные в эталонах, перечислены в `coreCoverage[].firmware` (36 моделей; у A3931/A3933/A3935/A3939
номер прошивки в эталоне не записан).

## 3. Покрытие по моделям

| Модель | Семейство        | Записей | Виды доказательств                                                      |
| ------ | ---------------- | ------: | ----------------------------------------------------------------------- |
| A3004  | singleState      |       4 | captureReplay×4                                                         |
| A3005  | singleWithPeers  |       9 | captureReplay×5, protocolFixture×4                                      |
| A3027  | singleState      |       6 | protocolFixture×6                                                       |
| A3028  | singleState      |       6 | legacyFixture×3, protocolFixture×3                                      |
| A3029  | singleState      |       6 | legacyFixture×3, protocolFixture×3                                      |
| A3030  | singleState      |       6 | protocolFixture×6                                                       |
| A3031  | separateIdentity |      11 | legacy×2, protocolFixture×9                                             |
| A3033  | singleState      |       4 | legacyFixture×1, protocolFixture×3                                      |
| A3035  | singleWithPeers  |      15 | legacyFixture×3, protocolFixture×12                                     |
| A3040  | singleWithPeers  |      15 | legacyFixture×3, protocolFixture×12                                     |
| A3062  | singleWithPeers  |      19 | captureReplay×5, protocolFixture×14                                     |
| A3116  | specialized      |       8 | legacyFixture×2, protocolFixture×6                                      |
| A3330  | dualWithPeers    |      16 | legacyFixture×4, protocolFixture×12                                     |
| A3388  | dualWithPeers    |      15 | legacyFixture×4, protocolFixture×11                                     |
| A3876  | dualWithPeers    |      18 | legacyFixture×5, protocolFixture×13                                     |
| A3909  | separateIdentity |       4 | legacyFixture×4                                                         |
| A3926  | separateIdentity |       5 | acknowledgement×1, protocolFixture×4                                    |
| A3930  | separateIdentity |       7 | acknowledgement×1, protocolFixture×6                                    |
| A3931  | separateIdentity |       4 | legacyFixture×1, protocolFixture×3                                      |
| A3933  | dualState        |       3 | legacyFixture×1, protocolFixture×2                                      |
| A3935  | separateIdentity |       4 | legacyFixture×1, protocolFixture×3                                      |
| A3936  | dualWithPeers    |      20 | acknowledgement×1, legacy×3, legacyFixture×2, protocolFixture×14        |
| A3939  | dualState        |       3 | legacyFixture×1, protocolFixture×2                                      |
| A3944  | dualState        |       6 | legacyFixture×6                                                         |
| A3945  | dualState        |       8 | legacy×1, legacyFixture×6, protocolFixture×1                            |
| A3947  | dualState        |      15 | acknowledgement×1, legacyFixture×5, protocolFixture×9                   |
| A3948  | dualState        |       6 | legacy×1, legacyFixture×4, protocolFixture×1                            |
| A3949  | dualState        |       9 | acknowledgement×1, captureReplay×4, protocolFixture×4                   |
| A3951  | separateIdentity |      11 | acknowledgement×1, protocolFixture×10                                   |
| A3952  | dualState        |      16 | acknowledgement×1, legacy×2, legacyFixture×2, protocolFixture×11        |
| A3953  | dualWithPeers    |       7 | legacyFixture×1, protocolFixture×6                                      |
| A3954  | dualWithPeers    |      27 | acknowledgement×1, captureReplay×1, legacyFixture×16, protocolFixture×9 |
| A3955  | dualWithPeers    |      17 | legacy×3, legacyFixture×4, protocolFixture×10                           |
| A3957  | dualWithPeers    |       6 | legacyFixture×2, protocolFixture×4                                      |
| A3959  | dualWithPeers    |      22 | legacy×1, legacyFixture×12, protocolFixture×9                           |
| A3968  | dualWithPeers    |      19 | legacy×5, legacyFixture×2, protocolFixture×12                           |
| D1101  | dualWithPeers    |      16 | legacy×1, legacyFixture×4, protocolFixture×11                           |
| D1202  | dualWithPeers    |      21 | acknowledgement×1, legacyFixture×10, protocolFixture×10                 |
| D1202C | dualWithPeers    |      21 | acknowledgement×1, legacyFixture×10, protocolFixture×10                 |
| D1301  | specialized      |      21 | acknowledgement×1, legacyFixture×7, protocolFixture×13                  |

## 4. Проверки на одной ревизии

Локальный гейт на `6835c0cc6` (Windows) и CI для этого SHA:

| Проверка                                                                                                                                                                                                                | Результат                                             |
| ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------- |
| `cargo fmt --all --check`                                                                                                                                                                                               | ok                                                    |
| `cargo check --locked --workspace --all-targets`                                                                                                                                                                        | ok                                                    |
| `cargo clippy --locked -p openscl4-models -p openscl4-session -p openscl4-protocol -p openscl4-diagnostics -p openscl4-transport-mock -p openscl4-transport -p openscl4-transport-windows --all-targets -- -D warnings` | ok                                                    |
| `cargo test -p openscl4-models -p openscl4-session -p openscl4-protocol -p openscl4-diagnostics -p openscl4-transport-mock`                                                                                             | 1310 passed, 0 failed; корпус 503 кадра (conformance) |
| `cargo test -p openscl4-models --no-default-features`                                                                                                                                                                   | 491 passed                                            |
| `cargo test -p openscl4-profiles` (миграция)                                                                                                                                                                            | 4 passed                                              |
| CLI-пилоты, 18 целей                                                                                                                                                                                                    | 101 passed                                            |
| `python -m unittest discover -s scripts/tests`                                                                                                                                                                          | 58 tests, OK                                          |
| Prettier-эквивалент по LF-блобам                                                                                                                                                                                        | 21 файл, ok                                           |

CI на этой ревизии:

- Linux `test`: <https://github.com/SckraT/OpenSCL4/actions/runs/46897331542>
- Windows `test windows`: <https://github.com/SckraT/OpenSCL4/actions/runs/46897338294>
- `lint`: <https://github.com/SckraT/OpenSCL4/actions/runs/46897170862>

История ревью и интеграции: PR [#237](https://github.com/SckraT/OpenSCL4/pull/237) (остаточная волна после
независимого ревью Standards × Spec), PR [#238](https://github.com/SckraT/OpenSCL4/pull/238) (агрегаты
модулей), PR [#228](https://github.com/SckraT/OpenSCL4/pull/228) (донорский стек A3062/A3954/A3949/A3953/A3957).

## 5. Что осталось за рамками приёмки

Семь `moduleOperations` остаются `parityPending` с точной причиной (см. матрицу):
A3954 `air_pressure`, `easy_chat`, `case_serial_number_and_firmware_version` (нет подтверждённого формата
или маскирования); `ambient_sound_mode_cycle` (A3955/A3959 регистрируют модуль, но записи нет);
`auto_power_off` (A3947/A3955 без session-теста); `reset_button_configuration` (A3955 без модельного
подтверждения); `sound_modes` (A3931/A3933/A3935/A3939 — legacy регистрирует NC/transparency подрежимы,
новая сессия поддерживает только ambient).

Отдельные настройки намеренно не перенесены и описаны в `missing`: отдельная запись wind-noise A3953;
подрежимы A3957 Adaptive/Train/Bus/MultiScene/EnvironmentDetection/manual вне `1..=5`; запись ambient-цикла
A3959; пользовательская кривая EQ A3909. Для моделей, где legacy-драйвер не предоставляет настройку,
итог приёмки — проверенный типизированный отказ до отправки кадра (`rejectedBeforeTransmission` /
`confirmedUnavailable`), а не пробел.

Аппаратная приёмка новых записей (реальные устройства, firmware-специфичные ответы) остаётся открытой и
должна выполняться отдельным прогоном; текущая сводка этого не заявляет.

## 6. Воспроизведение

```bash
cargo test --locked -p openscl4-models -p openscl4-session -p openscl4-protocol \
  -p openscl4-diagnostics -p openscl4-transport-mock
cargo test --locked -p openscl4-models --no-default-features
cargo test --locked -p openscl4-profiles
cargo test --locked -p openscq30-cli --test pilot_a3116 --test pilot_separate_identity \
  --test pilot_a3035 --test pilot_a3004_a3005_a3033 --test pilot_dual_battery \
  --test pilot_a3944_family --test pilot_dual_with_peers --test pilot_a3931 \
  --test pilot_a3933 --test pilot_a3027 --test pilot_a3953 --test pilot_a3957 \
  --test pilot_a3954 --test pilot_a3062 --test pilot_a3949 --test pilot_a3947_a3955 \
  --test pilot_d1301 --test pilot_d1202
python -m unittest discover -s scripts/tests
```
