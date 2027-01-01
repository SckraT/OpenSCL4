# Android. Матрица паритета

[Матрица Android](model-parity-android.json) сопоставляет исходное поведение приложения с результатами проверок модульной сессии. Исходная ревизия `ROOT_SHA` совпадает с `sourceRevision` и закреплена на [6ffbed9c3f25a13d8ee49e5377dcf43092dd2192](https://github.com/SckraT/OpenSCL4/tree/6ffbed9c3f25a13d8ee49e5377dcf43092dd2192/android). В [реестре источников](model-parity-provenance.json) сохранены фрагменты исходного кода, их пути, символы и контрольные суммы. Архив подтверждает исходные `callSites` и `legacy`. Для проверки текущего приложения нужны ссылки `evidence` на действующие тесты и записи прогонов.

[Проверки клиентов](architecture/parity.md#android) · [Виртуальная приёмка](https://github.com/SckraT/OpenSCL4/blob/8deca0437a59418d61a0ba61cec79b4a14c41895/docs/evidence/431-android-a6-acceptance.md) · [Подробные результаты](https://github.com/SckraT/OpenSCL4/blob/8deca0437a59418d61a0ba61cec79b4a14c41895/docs/evidence/431-android-parity.md) · [История миграции и ревью](https://github.com/SckraT/OpenSCL4/blob/7f0908ee1d6744618a6232d248e5faaa2013dfc5/docs/model-parity-android.md)

## Ключ, строка и статусы

Ключ строки модели составляют `code`, `operation` и `callSite`. Для каждой модели нужны четыре строки. Состав кодов и возможностей задаёт [матрица моделей](model-parity-1.2.json). Для общих функций приложения ключ состоит из операции и места вызова. Обязательные пары перечислены в `APPLICATION_ROWS` [валидатора](../scripts/model_parity_android.py).

| Операция                     | Место вызова            | Обязательные идентификаторы из `demoSettings` |
| ---------------------------- | ----------------------- | --------------------------------------------- |
| `read-settings`              | `device-settings-read`  | Все                                           |
| `write-settings`             | `device-settings-write` | `controls` и `actions`                        |
| `read-settings-notification` | `notification`          | Все                                           |
| `read-settings-widget`       | `widget`                | Все                                           |

- `legacySha` совпадает с `sourceRevision`. Значения, варианты, типы и диапазоны в `values` и условия в `availability` проверяются по [снимку исходного каталога](model-parity-android-legacy-demo.json) через [модуль пересчёта](../scripts/model_parity_android_facts.py). Сохранена [сверка каталога до удаления исходных драйверов](https://github.com/SckraT/OpenSCL4/blob/ce7b9725052a5eb54859ada28749911bbc4c8944/lib/tests/android_parity_demo_catalog.rs).
- `newPath` хранит проверяемый результат. Для `verified` нужна ссылка `test:путь::имя` на определение исполняемого теста или `run:путь::строка` на результат прогона. Для `gap` укажите зарегистрированный тикет и причину. Для `unknown` доказательства не указывают.
- В `capabilityGaps` учтены возможности, которым недостаёт подтверждения на одной или обеих [общих поверхностях](model-parity-surfaces.json), вместе с их `sharedExceptions`. Только для `resolved` обязательно доказательство результата Android через `test:` или `run:`. Решения Desktop и CLI не дают Android исключения.
- Идентификатор `exception` должен соответствовать [реестру Android](model-parity-android-exceptions.md). Поле `capabilityExceptions` ограничивает решение отдельной возможностью строки `verified` или `gap` и несовместимо с исключением для всей строки. `AEXC-001` защищает `serialNumber` и `caseSerialNumber`. Не публикуйте их в снимках, интерфейсе, уведомлении или виджете. Остальные возможности строки требуют собственной проверки.

## Контракт виртуальной приёмки

[Решение владельца](https://github.com/SckraT/OpenSCL4/issues/431#issuecomment-7800235061) допускает независимые протокольные эталоны для A3028, A3029, A3909, A3931, A3935, A3951 и A3955. Сохраните [базовый снимок](model-parity-android-baseline.json) и исходные байты. Добавляйте запись в [реестр фикстур](model-parity-android-fixtures.json) вместе с исполняемым тестом. Формат и допустимые независимые источники задают `validate_fixture_record` и `validate_fixture_registry` в [валидаторе контракта](../scripts/model_parity_android_contract.py).

1. Укажите стабильный `id`, код модели и возможность. Опишите вариант `state` с прошивкой, TWS, флагами и отсутствующими полями. В `lengthBytes` указывайте длину тела ответа `01 01` без заголовка, команды, длины и контрольной суммы. Например, кадр A3955 длиной 165 байт содержит 155 байт тела. Для A3909, A3951 и A3955 `bytesReference` указывает на исходный бинарный кадр.
2. Укажите происхождение, ревизию, преобразования, маскирование и границы доказательства в `provenance` и `evidenceBoundary`. Реконструкции маркируйте как `reconstruction`. Для `hardware_capture` обязателен `captureReference`. Исключите адреса, серийные номера и локальные абсолютные пути.
3. Для `provenance.basis` и `expected.basis` нужны независимые источники с проверяемыми якорями. В их число входят сохранённые исходники прежних драйверов, разрешённые документы, эталоны и строки матрицы. Изменяемый виртуальный ответчик и проверяемый кодек не могут сами подтвердить свой результат.
4. В `expected` проверьте доступность, чтение и запись для конкретного варианта. Проверяйте и доступность, и отказ при отсутствии поля, несовместимой прошивке, отключённом жесте или разрыве связи между наушниками. При отказе до отправки тело команды отсутствует. Для подтверждённой записи требуются команда, тело и `stateAfter`.
5. Только для действия `immersiveExperience` на A3955 в объекте `expected` допускается `"read": {"state": "unknown"}` без поля `value` при доступной записи. Пустой ACK, однозначно связанный с отправленной командой, означает `Accepted`. При потере подтверждения после отправки результатом будет `Unconfirmed`. Не заполняйте `stateAfter` из кеша. Сбросьте отметку принятого действия при смене цели или соединения. Другие сценарии, включая ACK для пользовательского EQ на A3909, проверяются отдельными тестами.

В [тестах моста](../android/src/modular/parity_contract.rs) задавайте ожидаемые пропуски для конкретного варианта состояния. Проверяйте отправленные кадры, отказ до отправки и итоговый снимок. Различайте Rust-тест моста, JVM-тест с привязками UniFFI, проверку Compose, системных компонентов и физического устройства. [Маршрут Android](architecture/overview.md#android) ведёт к проверке привязок.

## Команды

Запускайте из корня репозитория. На Windows можно заменить `python3` на `python`.

```sh
python3 scripts/model_parity_android.py --report
python3 scripts/model_parity_android.py --check
python3 scripts/model_parity_android.py --check --strict
python3 -m unittest discover -s scripts/tests -p "test_model_parity_android*.py"
python3 -m unittest scripts.tests.test_model_parity_provenance
```

[CI Android](../.github/workflows/test-android.yml) требует строгую проверку. Структурная ошибка, включая неверную ссылку, даёт код выхода 2. Незакрытый пробел в строгом режиме даёт код 1.
