# Приёмка паритета 40 моделей в модульном ядре 1.2.x

Ревизия проверок: `0ec9f5ab56661e5a7be492bab32cd05110364961` (`master`; после проверенной ревизии `3ec494635555b95d7280aedf751bb33bd2de6873` изменены только документация и workflow, кодовое дерево совпадает).
Дата: 2026-12-03. Задача: [#203](https://github.com/SckraT/OpenSCL4/issues/203) · методика: [#183](https://github.com/SckraT/OpenSCL4/issues/183) · контракт сессии: [#137](https://github.com/SckraT/OpenSCL4/issues/137).
Матрица: [снимок на ревизии проверок](https://github.com/SckraT/OpenSCL4/blob/0ec9f5ab56661e5a7be492bab32cd05110364961/docs/model-parity-1.2.json) · [JSON с уточнениями](model-parity-1.2.json) · [описание](model-parity-1.2.md).

## Итог

- 40 из 40 публичных `DeviceModel` сопоставлены с действующими legacy-драйверами, парсетами состояния,
  запросами подключения, модулями настроек и демонабором; список реестра сошёлся с матрицей.
- На одной ревизии прошли: корпус **503** исходящих кадров, модельные и семейные тесты, виртуальные
  CLI-пилоты (19 целей), диагностика с маскированием, миграция профилей; Windows и Linux CI.
- Приёмочные запуски на этой ревизии использовали эталоны действующих драйверов и виртуальный транспорт.
  Ранее сохранённые аппаратные захваты отмечены в `core/data`.

## 1. Реестр и матрица

`scripts/tests/test_model_parity.py::test_every_public_model_resolves_its_operations` сравнивает множество
кодов из `pub enum DeviceModel` (`lib/src/devices/device_model.rs`) с `models[]` матрицы: 40 кодов, без
дублей. Демонстрационная модель в публичный реестр не входит и проверяется отдельными тестами.

В уточнённой матрице 40 моделей, **477** записей `coreCoverage` (у каждой модели ≥1), 180
`operationVariants` (**0** `parityPending`), 103 `moduleOperations` (87 `confirmedReadBack`, 12
`confirmedState`, 3 `acceptedAck`, **1** `parityPending` с явной причиной). Словарь `result` проверяется
`scripts/tests/test_parity_vocabulary.py`; происхождение эталонов — `core/data/README.md`.

## 2. Доказательная база

Подсчёт по полю `core` всех 477 записей `coreCoverage`.

| Вид доказательства | Снимок `6835c0cc6` | После уточнения | Смысл                                                              |
| ------------------ | -----------------: | --------------: | ------------------------------------------------------------------ |
| `captureReplay`    |                 19 |              17 | воспроизведение аппаратного захвата                                |
| `protocolFixture`  |                278 |             300 | синтетический кадр или изменение байтов по известному формату      |
| `legacyFixture`    |                129 |             128 | эталон из теста или сборщика действующего драйвера                 |
| `legacy`           |                 19 |              19 | формат действующего драйвера без отдельного кадра                  |
| `acknowledgement`  |                 11 |              13 | проверка подтверждения приёма для действия без читаемого состояния |

У пяти записей A3004/A3005 уточнён вид доказательства. Исходные состояния взяты из маскированного
захвата Q20i и примера состояния Q11i в действующем драйвере. Ответы после записи режима и EQ у A3004,
а также EQ, таймера и флага multipoint у A3005 подготовлены для тестов по документированным полям
этих состояний. Такие записи отмечены как `protocolFixture`. Результаты протокольных тестов и SHA проверок
сохраняются. [Эталоны и происхождение кадров](../core/data/README.md#a3004-a3005-and-a3033-state-references)

В уточнённой матрице 422 записи `coreCoverage` явно ссылаются на тест. У остальных 55 указан источник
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

| Модель | Семейство        | Записей | Виды доказательств                                                       |
| ------ | ---------------- | ------: | ------------------------------------------------------------------------ |
| A3004  | singleState      |       4 | captureReplay×2, protocolFixture×2                                       |
| A3005  | singleWithPeers  |       9 | captureReplay×2, protocolFixture×7                                       |
| A3027  | singleState      |       6 | protocolFixture×6                                                        |
| A3028  | singleState      |       6 | protocolFixture×3, legacyFixture×3                                       |
| A3029  | singleState      |       6 | protocolFixture×3, legacyFixture×3                                       |
| A3030  | singleState      |       6 | protocolFixture×6                                                        |
| A3031  | separateIdentity |      11 | protocolFixture×9, legacy×2                                              |
| A3033  | singleState      |       4 | protocolFixture×3, legacyFixture×1                                       |
| A3035  | singleWithPeers  |      15 | protocolFixture×12, legacyFixture×3                                      |
| A3040  | singleWithPeers  |      15 | protocolFixture×12, legacyFixture×3                                      |
| A3062  | singleWithPeers  |      19 | captureReplay×5, protocolFixture×14                                      |
| A3116  | specialized      |       8 | protocolFixture×6, legacyFixture×2                                       |
| A3330  | dualWithPeers    |      16 | protocolFixture×12, legacyFixture×4                                      |
| A3388  | dualWithPeers    |      15 | protocolFixture×11, legacyFixture×4                                      |
| A3876  | dualWithPeers    |      18 | protocolFixture×13, legacyFixture×5                                      |
| A3909  | separateIdentity |       5 | legacyFixture×4, acknowledgement×1                                       |
| A3926  | separateIdentity |       5 | protocolFixture×4, acknowledgement×1                                     |
| A3930  | separateIdentity |       7 | protocolFixture×6, acknowledgement×1                                     |
| A3931  | separateIdentity |       6 | protocolFixture×5, legacyFixture×1                                       |
| A3933  | dualState        |       5 | protocolFixture×4, legacyFixture×1                                       |
| A3935  | separateIdentity |       6 | protocolFixture×5, legacyFixture×1                                       |
| A3936  | dualWithPeers    |      20 | protocolFixture×14, legacyFixture×2, legacy×3, acknowledgement×1         |
| A3939  | dualState        |       5 | protocolFixture×4, legacyFixture×1                                       |
| A3944  | dualState        |       6 | legacyFixture×6                                                          |
| A3945  | dualState        |       8 | protocolFixture×1, legacyFixture×6, legacy×1                             |
| A3947  | dualState        |      16 | protocolFixture×10, legacyFixture×5, acknowledgement×1                   |
| A3948  | dualState        |       6 | protocolFixture×1, legacyFixture×4, legacy×1                             |
| A3949  | dualState        |       9 | captureReplay×4, protocolFixture×4, acknowledgement×1                    |
| A3951  | separateIdentity |      11 | protocolFixture×10, acknowledgement×1                                    |
| A3952  | dualState        |      16 | protocolFixture×11, legacyFixture×2, legacy×2, acknowledgement×1         |
| A3953  | dualWithPeers    |       8 | protocolFixture×7, legacyFixture×1                                       |
| A3954  | dualWithPeers    |      33 | captureReplay×4, protocolFixture×12, legacyFixture×16, acknowledgement×1 |
| A3955  | dualWithPeers    |      20 | protocolFixture×12, legacyFixture×4, legacy×3, acknowledgement×1         |
| A3957  | dualWithPeers    |       6 | protocolFixture×4, legacyFixture×2                                       |
| A3959  | dualWithPeers    |      23 | protocolFixture×10, legacyFixture×12, legacy×1                           |
| A3968  | dualWithPeers    |      19 | protocolFixture×12, legacyFixture×2, legacy×5                            |
| D1101  | dualWithPeers    |      16 | protocolFixture×11, legacyFixture×4, legacy×1                            |
| D1202  | dualWithPeers    |      21 | protocolFixture×10, legacyFixture×10, acknowledgement×1                  |
| D1202C | dualWithPeers    |      21 | protocolFixture×10, legacyFixture×10, acknowledgement×1                  |
| D1301  | specialized      |      21 | protocolFixture×13, legacyFixture×7, acknowledgement×1                   |

## 4. Проверки на одной ревизии

Локальный гейт на `3ec494635` (Windows) и CI для этой ревизии:

| Проверка                                                                                                                                                                                                                | Результат                                             |
| ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------- |
| `cargo fmt --all --check`                                                                                                                                                                                               | ok                                                    |
| `cargo check --locked --workspace --all-targets`                                                                                                                                                                        | ok                                                    |
| `cargo clippy --locked -p openscl4-models -p openscl4-session -p openscl4-protocol -p openscl4-diagnostics -p openscl4-transport-mock -p openscl4-transport -p openscl4-transport-windows --all-targets -- -D warnings` | ok                                                    |
| `cargo test -p openscl4-models -p openscl4-session -p openscl4-protocol -p openscl4-diagnostics -p openscl4-transport-mock`                                                                                             | 1373 passed, 0 failed; корпус 503 кадра (conformance) |
| `cargo test -p openscl4-transport-windows`                                                                                                                                                                              | 2 passed                                              |
| `cargo test -p openscl4-models --no-default-features`                                                                                                                                                                   | 510 passed                                            |
| `cargo test -p openscl4-profiles` (миграция)                                                                                                                                                                            | 4 passed                                              |
| `cargo test -p openscq30-cli --bin openscq30`                                                                                                                                                                           | 32 passed                                             |
| CLI-пилоты, 19 целей                                                                                                                                                                                                    | 106 passed                                            |
| `python -m unittest discover -s scripts/tests`                                                                                                                                                                          | 58 tests, OK                                          |
| Prettier-эквивалент по LF-блобам                                                                                                                                                                                        | 22 файла, ok                                          |

CI на этой ревизии:

- Linux `test`: <https://github.com/SckraT/OpenSCL4/actions/runs/46979243865>
- Windows `test windows`: <https://github.com/SckraT/OpenSCL4/actions/runs/46979243877>. Первая
  попытка упала на `openscl4-transport-windows::tests::shares_socket_bytes_and_releases_a_pending_read_on_close`
  (`Elapsed` по пятисекундному таймауту теста); повтор упавших заданий (попытка 2) прошёл.
- `lint`: <https://github.com/SckraT/OpenSCL4/actions/runs/46979243810>

Тот же код на Windows проверен прогоном PR [#249](https://github.com/SckraT/OpenSCL4/pull/249):
<https://github.com/SckraT/OpenSCL4/actions/runs/46975712691> зелёный на идентичном дереве.
Интеграционный набор CLI в обоих CI-прогонах этой ревизии составил 19 целей и 106 тестов. Команда
для модульных тестов CLI приведена отдельно в разделе [«Воспроизведение»](#6-воспроизведение).

История ревью и интеграции: PR [#228](https://github.com/SckraT/OpenSCL4/pull/228) (донорский стек
A3062/A3954/A3949/A3953/A3957), PR [#237](https://github.com/SckraT/OpenSCL4/pull/237) (остаточная волна
после независимого ревью Standards × Spec), PR [#238](https://github.com/SckraT/OpenSCL4/pull/238) (агрегаты
модулей), PR [#240](https://github.com/SckraT/OpenSCL4/pull/240) (сверка доказательств),
PR [#241](https://github.com/SckraT/OpenSCL4/pull/241) (закреплённые проверки A3947/A3955),
PR [#242](https://github.com/SckraT/OpenSCL4/pull/242) (цикл A3955/A3959),
PR [#243](https://github.com/SckraT/OpenSCL4/pull/243) (подрежимы A3931/A3933/A3935/A3939),
PR [#244](https://github.com/SckraT/OpenSCL4/pull/244) (A3954 Easy Chat/давление/серийник),
PR [#245](https://github.com/SckraT/OpenSCL4/pull/245) (A3953 wind-noise и сверка отказов),
PR [#246](https://github.com/SckraT/OpenSCL4/pull/246) (разбор A3062 peer-cycle).

## 5. Что осталось за рамками приёмки

После аппаратной приёмки A3954 серийный номер кейса полностью скрывается по решению о приватности.
Прошивка кейса доступна в состоянии сессии, модуль отмечен `confirmedState`.
[Решение #138](https://github.com/SckraT/OpenSCL4/issues/138#issuecomment-7133949820)

Другие завершённые операции волны переведены в
`confirmedReadBack`/`confirmedState`/`acceptedAck`: автоотключение A3947/A3955 и сброс A3955
(`a3947_a3955.rs`), цикл ambient-режимов A3955/A3959 (`06 82`, `a3944_family.rs`), Easy Chat и давление
A3954 (`a3954_parity.rs`), подрежимы ANC/прозрачности A3931/A3933/A3935/A3939 (Refs #193), отдельная
запись wind-noise A3953 (Refs #197).

Пользовательская кривая EQ A3909 перенесена по legacy-формату `02 81`. Виртуальный транспорт
подтверждает кадр и статус `Accepted` по ACK. Полосы отсутствуют в известном формате ответа
`01 01`, поэтому матрица использует `acceptedAck` для пользовательской кривой.
[Эталон и тест сессии](../core/data/README.md#separate-identity-tws-reference)

Подрежимы A3957 Adaptive/Train/Bus/MultiScene/EnvironmentDetection/manual вне `1..=5` дают
паритетные типизированные отказы, потому что legacy не
регистрирует их как выбираемые настройки. У A3027/A3028/A3029/A3030/A3031 поддерживается основной режим
`Transparency`. Отдельный выбор подрежима прозрачности отклоняется до отправки кадра, поскольку список
`transparency_modes` в legacy пуст. Для моделей, где драйвер не предоставляет настройку, итог приёмки
фиксируется типизированным отказом до отправки кадра.

### Аппаратный прогон A3954

**Принято на Windows для Liberty 4 Pro A3954.** Прогон 2026-12-03 по RFCOMM выполнен на
прошивке наушников 04.29 и кейса 01.58. Базовый аппаратный пилот смены режима уже подтверждён
на [Windows](https://github.com/SckraT/OpenSCL4/issues/154) и
[Linux](https://github.com/SckraT/OpenSCL4/issues/155).

Исходная сборка `0ec9f5ab5` отправляла флаги `07 87` в порядке состояния `01 01`. При возврате
барометра кейс включил пульт камеры. Повторный прогон с исправленным порядком записи подтвердил
изменение и возврат барометра. [Порядок флагов и происхождение формата](../core/data/README.md#a3954-case-feature-write-order)

Пилот подтвердил `Applied` для записи и возврата 15 настроек. Смена языка кейса на китайский
подтвердилась перед обрывом связи. Английский восстановлен в новой сессии и подтверждён контрольным
чтением. Исправленная сборка использовала временные команды восстановления языка и продолжения
оставшихся шагов. Итоговое чтение совпало с исходным по всем 19 стабильным полям.

Первый цикл multipoint подтвердил подключение второго источника. Подтверждение отключения истекло
по таймауту. Контрольное чтение показало один активный источник. Повторный цикл подтвердил
`[true, false]` → `[true, true]` → `[true, false]` и вернул `restored: true`. В новой сессии
активным остался ПК. Результат зафиксирован в очищенных отчётах пилота. Эталоны страниц в тестах
используют синтетические идентификаторы.

Прямая запись EQ проверена по исходящему эталону и модельному ответу с обоими каналами. Тесты
приватности проверяют сокрытие серийников устройства и кейса в состоянии и диагностическом ZIP.
[Запись EQ](../core/crates/session/tests/a3954_parity.rs) ·
[Проверка приватности](../core/crates/session/tests/diagnostics.rs) ·
[Задача #202](https://github.com/SckraT/OpenSCL4/issues/202)

### Аппаратный прогон A3949

Проведён на физическом P20i (общий код A3949; P25i и R50i засчитываются по тому же коду и их эталонам),
прошивка 14.43 на обоих наушниках, Windows RFCOMM, 2026-12-03. Методика: read-only чтение до цикла →
`--cycle-settings` → read-only чтение в новом подключении. Очищенный снимок пилота содержит
`twsStatus` (`connected`, `host`), `equalizer` (`presetId`, `bands`), `touchTone` и `buttonActions`
(обе половины каждой записи), поэтому исходное и финальное чтения сравниваются напрямую.

| Прогон                           | TWS-состояние                              | Запись                                                | Результат записи | Возврат                                                               | Исходное и финальное чтение                                                                 |
| -------------------------------- | ------------------------------------------ | ----------------------------------------------------- | ---------------- | --------------------------------------------------------------------- | ------------------------------------------------------------------------------------------- |
| Оба наушника                     | connected, host Right, 100/80%             | EQ Piano (14), touch tone, жест Right Single = 2      | `Applied`        | `Applied`: SoundcoreSignature (0), исходный touch tone, исходный жест | Совпадают по `twsStatus`, `equalizer`, `touchTone`, `buttonActions`; батарея может меняться |
| Один наушник (левый отсутствует) | disconnected, host Right, leftPercent null | touch tone, жест Right Single = 2; EQ-шаг отсутствует | `Applied`        | `Applied`: исходный touch tone, исходный жест                         | Совпадают; EQ-шаг недоступен при одном наушнике                                             |

- Аппаратно проверена только пара пресетов SoundcoreSignature (0) ↔ Piano (14): цикл переключил и
  вернул оба значения. Остальные 20 legacy-пресетов покрыты модельными тестами
  (`every_legacy_preset_is_writable_and_other_ids_are_not`), их состав не заявляется как аппаратный.
  Состояние содержит и id пресета, и десять байт полос, поэтому read-back сравнивает оба поля.
- В раннем прогоне первая запись EQ сразу после переподключения вернула `changeError`.
  Контрольное чтение показало исходный Signature, возврат получил `Applied`, повтор после паузы прошёл.
- Сторона жеста выбирается по `twsStatus.host`: при одном наушнике это присутствующий наушник, а
  запись идёт в disconnected-половину его записи. Неизвестный host оставляет шаг недоступным
  (`buttonAction.result = "Unavailable"`), а смена host в свежем pre-read отклоняется до кадра
  (`refuses_a_one_earbud_button_write_when_the_fresh_host_side_changed`).
- Сброс жестов выполнен в предыдущем прогоне отдельным `--reset-buttons` с явного согласия владельца
  (`Accepted` по ACK); повторно не выполнялся, пост-сбросное состояние не измеряется.
- Пользовательская кривая EQ недоступна (типизированный отказ до кадра). Сырые кадры, MAC и серийные
  номера не сохранялись: в отчёте только модель, прошивка, TWS-состояние, проценты заряда и результаты
  операций.

### Аппаратный прогон A3062 multipoint-цикла

**Принято на Windows для A3062 с прошивкой 04.39.** Прогон 2026-12-03 выполнен через модульную
сессию на ревизии `f23915c44fdb9d1edd1040d44a4da775a1fe0e40`. Временная сборка пилота добавляла
экспорт диагностики, время обмена, номера страниц и флаги источников. Пилот определил тестовый
телефон по непрозрачному идентификатору источника, отключённого перед циклом. ПК оставался активным.

| Обмен                          | Время от отправки действия | Наблюдение                                       |
| ------------------------------ | -------------------------- | ------------------------------------------------ |
| `0B 82` → первый ответ `0B 01` | 538 мс                     | Страница 1/1. Флаги `[false, true, false]`.      |
| `0B 82` → повторный `0B 01`    | 1 078 мс                   | Страница 1/1. Флаги `[true, true, false]`.       |
| Ответ `0B 82`                  | 1 280 мс                   | Ответ из шести байт после подтверждения списком. |
| Ответ `0B 81`                  | 20 мс                      | Ответ из шести байт.                             |
| `0B 81` → ответ `0B 01`        | 661 мс                     | Страница 1/1. Флаги `[false, true, false]`.      |

После паузы 500 мс сессия повторила опрос и получила полный список с новым флагом в пределах
общего бюджета 4 с. Пилот завершился с кодом 0 и `restored: true`. Контрольное чтение с новым
RFCOMM-соединением подтвердило `[false, true, false]`. В таблице сохранены только очищенные
метаданные обмена. SHA-256 исходного очищенного ZIP захвата
`6ca9585831eea1eb570335cba31aa257daf2e014a944b667472629ffc9a5ca98`.
Этот прогон подтверждает одностраничный список из трёх источников на указанной прошивке.
[Задача #200](https://github.com/SckraT/OpenSCL4/issues/200)

**Предыдущий прогон.** Прогон `20261202-173225-947-A3062-hardware-Peers` (ревизия `b4d8750e`,
прошивка 04.39, фаза `Peers`)
не подтвердил цикл переключения источника. `04-BeforePeers` и `05-PeerCycle.initial` показали
`[true, false, false]`: устройство помнит три источника, активен нулевой. Цикл выбрал `peer: 1` и
записал `afterConnect: null`, `afterDisconnect: null`, `connectError: "device write could not be
confirmed: session timed out during Receive"`, `restoreError: "the confirmed peer list is unavailable"`,
`restored: false`. Код выхода 1. Контрольное чтение `99-AfterFailure` снова показало флаги
`[true, false, false]` в этом порядке.

Сессия завершила предчтение `0B 01` и отправила `0B 82`. Ошибка `Unconfirmed` на этапе `Receive`
фиксирует таймаут подтверждения. Журнал совместим с потерей или неполнотой ответа `0B 01`, а также с
полным ответом с прежним флагом и таймаутом следующего опроса. Для различения этих случаев нужна
последовательность ответов. На момент восстановления подтверждённый список был недоступен, поэтому
пилот завершил попытку восстановления до отправки кадра отключения. Флаги различались между
подключениями, но в отчётах есть только позиции. По ним нельзя установить, поменялся ли порядок тех же
источников.

Причина прежнего таймаута остаётся неизвестной. Тесты сессии проверяют перестановку, вставку и замену
записи и поведение при неподтверждённом списке. Тесты пилота проверяют отчёт о восстановлении
и отказ от отправки кадра по неподтверждённому списку.
[Тесты сессии](../core/crates/session/tests/a3062_parity.rs) · [Тесты пилота](../cli/src/cli/pilot.rs)

## 6. Воспроизведение

```bash
cargo test --locked -p openscl4-models -p openscl4-session -p openscl4-protocol \
  -p openscl4-diagnostics -p openscl4-transport-mock
cargo test --locked -p openscl4-models --no-default-features
cargo test --locked -p openscl4-profiles
cargo test --locked -p openscq30-cli --bin openscq30
cargo test --locked -p openscq30-cli --test pilot_a3116 --test pilot_separate_identity \
  --test pilot_a3035 --test pilot_a3004_a3005_a3033 --test pilot_dual_battery \
  --test pilot_a3944_family --test pilot_dual_with_peers --test pilot_a3931 \
  --test pilot_a3933 --test pilot_a3027 --test pilot_a3953 --test pilot_a3957 \
  --test pilot_a3954 --test pilot_a3062 --test pilot_a3949 --test pilot_a3028 \
  --test pilot_a3947_a3955 --test pilot_d1301 --test pilot_d1202
python -m unittest discover -s scripts/tests
```
