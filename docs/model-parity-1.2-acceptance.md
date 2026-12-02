# Приёмка паритета 40 моделей в модульном ядре 1.2.x

Ревизия проверок: `6835c0cc6d8052b399aac01b84c3dbff2eae77bb` (`master`, merge PR #238 после #237).
Дата: 2026-12-02. Задача: [#203](https://github.com/SckraT/OpenSCL4/issues/203) · методика: [#183](https://github.com/SckraT/OpenSCL4/issues/183) · контракт сессии: [#137](https://github.com/SckraT/OpenSCL4/issues/137).
Матрица: [снимок на ревизии проверок](https://github.com/SckraT/OpenSCL4/blob/6835c0cc6d8052b399aac01b84c3dbff2eae77bb/docs/model-parity-1.2.json) · [JSON с уточнениями](model-parity-1.2.json) · [описание](model-parity-1.2.md).

## Итог

- 40 из 40 публичных `DeviceModel` сопоставлены с действующими legacy-драйверами, парсетами состояния,
  запросами подключения, модулями настроек и демонабором; список реестра сошёлся с матрицей.
- На одной ревизии прошли: корпус **503** исходящих кадров, модельные и семейные тесты, виртуальные
  CLI-пилоты (18 целей), диагностика с маскированием, миграция профилей; Windows и Linux CI.
- Приёмочные запуски на этой ревизии использовали эталоны действующих драйверов и виртуальный транспорт.
  Ранее сохранённые аппаратные захваты отмечены в `core/data`.

## 1. Реестр и матрица

`scripts/tests/test_model_parity.py::test_every_public_model_resolves_its_operations` сравнивает множество
кодов из `pub enum DeviceModel` (`lib/src/devices/device_model.rs`) с `models[]` матрицы: 40 кодов, без
дублей. Демонстрационная модель в публичный реестр не входит и проверяется отдельными тестами.

Матрица на этой ревизии: 40 моделей, **467** записей `coreCoverage` (у каждой модели ≥1), 180
`operationVariants` (**0** `parityPending`), 103 `moduleOperations` (85 `confirmedReadBack`, 11
`confirmedState`, 3 `acceptedAck`, **4** `parityPending` с явной причиной). Словарь `result` проверяется
`scripts/tests/test_parity_vocabulary.py`; происхождение эталонов — `core/data/README.md`.

## 2. Доказательная база

Подсчёт по полю `core` всех 467 записей `coreCoverage`.

| Вид доказательства | Снимок `6835c0cc6` | После уточнения | Смысл                                                              |
| ------------------ | -----------------: | --------------: | ------------------------------------------------------------------ |
| `captureReplay`    |                 19 |              14 | воспроизведение аппаратного захвата                                |
| `protocolFixture`  |                278 |             293 | синтетический кадр или изменение байтов по известному формату      |
| `legacyFixture`    |                129 |             129 | эталон из теста или сборщика действующего драйвера                 |
| `legacy`           |                 19 |              19 | формат действующего драйвера без отдельного кадра                  |
| `acknowledgement`  |                 11 |              12 | проверка подтверждения приёма для действия без читаемого состояния |

У пяти записей A3004/A3005 уточнён вид доказательства. Исходные состояния взяты из маскированного
захвата Q20i и примера состояния Q11i в действующем драйвере. Ответы после записи режима и EQ у A3004,
а также EQ, таймера и флага multipoint у A3005 подготовлены для тестов по документированным полям
этих состояний. Такие записи отмечены как `protocolFixture`. Результаты протокольных тестов и SHA проверок
сохраняются. [Эталоны и происхождение кадров](../core/data/README.md#a3004-a3005-and-a3033-state-references)

В уточнённой матрице 411 записей `coreCoverage` явно ссылаются на тест. У остальных 56 указан источник
кадра или формата, в отдельных случаях есть ссылка на аппаратный прогон. Наличие `missing` зависит
от записи. Для проверки происхождения ответа после записи смотрите вид доказательства, документацию
эталона и тест. [Происхождение эталонов](../core/data/README.md#provenance)

Поле `coreCoverage[].firmware` заполнено у 36 моделей. У остальных четырёх зафиксированы следующие
значения в тестовых эталонах, версия реальной прошивки для этих сценариев не подтверждена.

| Модели        | Значение в эталоне                                                                          |
| ------------- | ------------------------------------------------------------------------------------------- |
| A3931 и A3935 | `00.00` в примере идентификации. Тест декодирования отдельно подставляет `12.34` и `56.78`. |
| A3933 и A3939 | `00.00` в примере состояния, используемом в тесте сессии.                                   |

[Эталон A3931/A3935](../core/data/a3931-a3935-state-reference.json) ·
[Эталон A3933/A3939](../core/data/a3933-a3939-state-reference.json)

## 3. Покрытие по моделям

Виды доказательств приведены по матрице с уточнённым происхождением кадров.

| Модель | Семейство        | Записей | Виды доказательств                                                      |
| ------ | ---------------- | ------: | ----------------------------------------------------------------------- |
| A3004  | singleState      |       4 | captureReplay×2, protocolFixture×2                                      |
| A3005  | singleWithPeers  |       9 | captureReplay×2, protocolFixture×7                                      |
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
| A3931  | separateIdentity |       6 | legacyFixture×1, protocolFixture×5                                      |
| A3933  | dualState        |       5 | legacyFixture×1, protocolFixture×4                                      |
| A3935  | separateIdentity |       6 | legacyFixture×1, protocolFixture×5                                      |
| A3936  | dualWithPeers    |      20 | acknowledgement×1, legacy×3, legacyFixture×2, protocolFixture×14        |
| A3939  | dualState        |       5 | legacyFixture×1, protocolFixture×4                                      |
| A3944  | dualState        |       6 | legacyFixture×6                                                         |
| A3945  | dualState        |       8 | legacy×1, legacyFixture×6, protocolFixture×1                            |
| A3947  | dualState        |      16 | acknowledgement×1, legacyFixture×5, protocolFixture×10                  |
| A3948  | dualState        |       6 | legacy×1, legacyFixture×4, protocolFixture×1                            |
| A3949  | dualState        |       9 | acknowledgement×1, captureReplay×4, protocolFixture×4                   |
| A3951  | separateIdentity |      11 | acknowledgement×1, protocolFixture×10                                   |
| A3952  | dualState        |      16 | acknowledgement×1, legacy×2, legacyFixture×2, protocolFixture×11        |
| A3953  | dualWithPeers    |       7 | legacyFixture×1, protocolFixture×6                                      |
| A3954  | dualWithPeers    |      27 | acknowledgement×1, captureReplay×1, legacyFixture×16, protocolFixture×9 |
| A3955  | dualWithPeers    |      19 | legacy×3, legacyFixture×4, protocolFixture×12                           |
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

В обоих CI-прогонах набор CLI включал также `pilot_a3028` и составил 19 целей и 106 тестов.

История ревью и интеграции: PR [#237](https://github.com/SckraT/OpenSCL4/pull/237) (остаточная волна после
независимого ревью Standards × Spec), PR [#238](https://github.com/SckraT/OpenSCL4/pull/238) (агрегаты
модулей), PR [#228](https://github.com/SckraT/OpenSCL4/pull/228) (донорский стек A3062/A3954/A3949/A3953/A3957).

## 5. Что осталось за рамками приёмки

Пять `moduleOperations` оставались `parityPending` с точной причиной (см. матрицу):
A3954 `air_pressure`, `easy_chat`, `case_serial_number_and_firmware_version` (нет подтверждённого формата
или маскирования); `ambient_sound_mode_cycle` (A3955/A3959 регистрируют модуль, но записи нет);
`sound_modes` (A3931/A3933/A3935/A3939 — legacy регистрирует NC/transparency подрежимы, новая сессия
поддерживала только ambient).

Последний пункт закрыт пакетом подрежимов (Refs #193): для всех четырёх моделей перенесены выбор
ANC-подрежима (`SetAmbientNoiseCancelingMode`, упорядоченная legacy-последовательность `06 81` с ACK на
кадр) и выбор подрежима прозрачности (`SetTransparencyMode`, один кадр с сохранением ambient-режима и
соседних байтов); каждый результат подтверждается свежим `01 01`, а неподтверждённый промежуточный кадр
или изменённое соседнее поле дают типизированную ошибку. У каждого кода появились записи
`writeNoiseCancelingSubmode` и `writeTransparencySubmode` с точным тестом, регистрации пар записаны в
`operationVariants`, агрегат `sound_modes` стал `confirmedReadBack`. В текущей матрице `parityPending`
остаётся у четырёх ключей: `air_pressure`, `easy_chat`, `case_serial_number_and_firmware_version` и
`ambient_sound_mode_cycle`.

Проверки автоотключения A3947/A3955 (60 минут, тело `01 86 [1, 3]`, подтверждение свежим `01 01`
в 154..156 и 139..141) и сброса кнопок A3955 (ACK-only `04 82`) закреплены в
`core/crates/session/tests/a3947_a3955.rs`; агрегаты `auto_power_off` и
`reset_button_configuration` переведены в `confirmedReadBack` и `acceptedAck`.

Отдельные настройки намеренно не перенесены и описаны в `missing`: отдельная запись wind-noise A3953;
подрежимы A3957 Adaptive/Train/Bus/MultiScene/EnvironmentDetection/manual вне `1..=5`; запись ambient-цикла
A3959; пользовательская кривая EQ A3909. Для моделей, где legacy-драйвер не предоставляет настройку,
итог приёмки — проверенный типизированный отказ до отправки кадра (`rejectedBeforeTransmission` /
`confirmedUnavailable`), а не пробел. Выбор прозрачности у A3027/A3028/A3030/A3031 — тот же типизированный
отказ: legacy-регистрация держит `transparency_modes` пустым.

Аппаратная приёмка новых записей (реальные устройства, firmware-специфичные ответы) остаётся открытой и
должна выполняться отдельным прогоном; текущая сводка этого не заявляет.

### Аппаратный прогон A3062: multipoint-цикл (открыт)

Прогон `20261202-173225-947-A3062-hardware-Peers` (ревизия `b4d8750e`, прошивка 04.39, фаза `Peers`)
не подтвердил цикл переключения источника. `04-BeforePeers` и `05-PeerCycle.initial` показали
`[true, false, false]`: устройство помнит три источника, активен нулевой. Цикл выбрал `peer: 1` и
записал `afterConnect: null`, `afterDisconnect: null`, `connectError: "device write could not be
confirmed: session timed out during Receive"`, `restoreError: "the confirmed peer list is unavailable"`,
`restored: false`; код выхода 1. `99-AfterFailure` прочитал исходное состояние `[true, false, false]`,
то есть сохранившегося изменения не осталось.

Ошибка `Unconfirmed`, а не `ReadTimeout`, означает, что свежее предчтение `0B 01` завершилось и кадр
`0B 82` ушёл: подтверждение потеряно на сборке полного списка после кадра — неполный список не
публикуется, а полный не сложился за общий бюджет 4 с. Восстановление отказано типизированно до кадра:
идентификатор не угадывался. Ранние прогоны дня давали `[true, true, false]` и `[false, true, false]`,
поэтому устройство переставляет запомненные источники между подключениями; выбор индекса в отдельной
сессии не доказывает выбор того же физического источника.

Статус multipoint A3062 остаётся **OPEN**: подтверждения записи нет, `restored: true` не заявляется.
Для закрытия нужен захват ответов `0B 01` после `0B 82` (число и индексы страниц, `total_packets`,
флаги и порядок записей) либо диагностическая строка о принятых страницах каждого чтения списка, а
также токен выбранного peer, связывающий выбор и цикл в разных сессиях. Класс воспроизведён
детерминированно: `core/crates/session/tests/a3062_parity.rs` (перестановка, вставка и замена записи,
неподтверждённый список) и `cli/src/cli/pilot.rs` (отчёт и отсутствие угаданного restore-кадра).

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
