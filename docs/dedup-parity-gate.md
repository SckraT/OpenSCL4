# Гейт паритета: модель × возможность × поверхность

**Фаза:** 0.2 плана дедупликации ([#312](https://github.com/SckraT/OpenSCL4/issues/312), план §2).
**Снимок:** `origin/master` `682dde797` (baseline дедупликации), 2026-12-11; после заполнения
A3954 — база `bbcd022e8`, после batch 2 — база `029fab46f`, после batch 3 — база `074510ccd`,
после batch 4 — база `78f3ed851`, после batch 5 — база `5229bc741`, после batch 6 — база
`25c94331f`, после batch 7 — база `d63e75b67`, после wave 1 — база `3bbed5555`, после wave 2
(пресеты эквалайзера) — база `511e0094f`, после wave 3 (управляемые группы) — база
`f240a5537` (см. §8).
**Статус:** гейт построен, схема и тесты зелёные, `--check` **красный** — это честный baseline,
а не ошибка. Матрица заполнена не полностью: `unknown` — нормальное стартовое состояние;
разобраны пример A3954, batch 2 (восемь моделей), batch 3 (семь моделей, 171 клетка), batch 4
(шесть моделей, 174 клетки), batch 5 (шесть моделей, 216 клеток), batch 6 (шесть моделей,
288 клеток), batch 7 (шесть моделей, 351 клетка), wave 1 (189 клеток информации устройства
на девяти одиночных и двадцати четырёх парных моделях), wave 2 (72 клетки пресетов
эквалайзера на 36 моделях) и wave 3 (126 клеток управляемых групп звуковых режимов).

Гейт отвечает на один вопрос на каждую строку матрицы: **возможность модели доступна на
поверхности, и где доказательство?** Продуктовый PR дедупликации (Ф0/R1–R8) не начинается, пока
`--check` не зелёный: только тогда можно доказать, что удаление легаси не отнимает у пользователя
ни одной возможности. Android исключён сознательно (план §2, Q14).

## 1. Файлы

| Файл                                                                                            | Роль                                                                         |
| ----------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------- |
| [`model-parity-surfaces.json`](model-parity-surfaces.json)                                      | Матрица 40 моделей × возможности × 3 поверхности.                            |
| [`model-parity-exceptions.md`](model-parity-exceptions.md)                                      | Единственный реестр принятых исключений; парсится гейтом.                    |
| [`model-parity-fill-a3954.md`](model-parity-fill-a3954.md)                                      | Пример заполнения одной модели: методика, доказательства, остаток, проверки. |
| [`scripts/model_parity_surfaces.py`](../scripts/model_parity_surfaces.py)                       | `--report` (advisory) и `--check` (гейт).                                    |
| [`scripts/tests/test_model_parity_surfaces.py`](../scripts/tests/test_model_parity_surfaces.py) | Тесты схемы, доказательств, исключений и дрейфа матрицы.                     |
| [`model-parity-1.2.json`](model-parity-1.2.json)                                                | Вход: инвентарь возможностей и операций; гейт сверяется с ним.               |

## 2. Поверхности

| Поверхность       | Что это                                                                                           | Чем подтверждается `verified`                                                                                                      |
| ----------------- | ------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------- |
| `release-desktop` | Релизное окно по умолчанию (`openscl4`), legacy-контроллер. Это **референсная** сторона паритета. | Записанное наблюдение legacy-деморежима в матрице (`demoSettings`) плюс исходники релизного окна. Это наблюдение, а не UIA-прогон. |
| `desktop-pilot`   | `openscl4 --desktop-pilot`: то же окно на модульной сессии (`SessionHandle`).                     | `test:` или `run:` — тест пилота/`app_wiring`/`app_modes`/`app_eq` или закоммиченный прогон.                                       |
| `cli`             | `openscl4 device`: `list-settings` / `setting` на модульной сессии.                               | `test:` или `run:` — интеграционный тест CLI или прогон.                                                                           |

Android (`compose`/`UniFFI`) в гейт не входит: у него собственный сервис и собственный пилот со
своей приёмкой, он уходит тем же переключателем #278. Это записано в `android`-секции JSON и
проверяется тестом.

Колонка `release-desktop` — референс: что было у пользователя до дедупликации. Колонки
`desktop-pilot` и `cli` — то, что должно сохраниться после. Если референсная возможность не
подтверждена на модульных поверхностях, строка блокирует гейт (или уходит в исключения).

## 3. Схема данных

`docs/model-parity-surfaces.json` (schemaVersion 1) содержит:

- `models[]` — 40 публичных кодов. У модели: `code`, `family`, `backend` и `capabilities`.
- `capabilities[]` — по одной строке на каждый id из `demoSettings` модели
  (`information`, `controls`, `actions`). `id` — имя настройки, `group` — группа. Набор и порядок
  строк **точно** совпадают с матрицей: тест падает на любом дрейфе.
- `backend` — `modules`, `operations` (порядок `coreCoverage[].operation`) и `variants`
  (порядок `operationVariants`); гейт сверяет их с `model-parity-1.2.json`. Так `coreCoverage` и
  `operationVariants` используются как вход, но не изображают проверку поверхности.
- `application[]` — 5 прикладных возможностей окна (`app:`), у них две поверхности:
  `release-desktop` и `desktop-pilot`; CLI — поверхность настроек устройства, оконные
  возможности в ней не измеряются. Инвентарь фиксирован: удаление или добавление строки — ошибка
  гейта, как и дрейф моделей.
- `gatePolicy` — принимающие статусы (`verified`, `exception`) и блокирующие (`missing`, `unknown`);
  гейт сверяет поле с константами скрипта, поэтому политика не может разойтись с `--check`.
  Верхнеуровневые `matrix` и `exceptions` тоже сверяются с реальными путями.

Строка возможности выглядит так:

```json
{
    "id": "serialNumber",
    "group": "information",
    "release-desktop": {
        "status": "verified",
        "evidence": [
            "matrix:docs/model-parity-1.2.json#A3004/demoSettings/information"
        ]
    },
    "desktop-pilot": {
        "status": "exception",
        "exception": "EXC-001",
        "evidence": [
            "doc:docs/development.md::no address, serial or Bluetooth name on a card"
        ]
    },
    "cli": {
        "status": "exception",
        "exception": "EXC-001",
        "evidence": [
            "doc:docs/development.md::Only the model and firmware are published"
        ]
    }
}
```

`unknown` записывается строкой (`"cli": "unknown"`) и не может нести доказательства.

## 4. Статусы и доказательства

| Статус      | Смысл                                                     | Требования                                                                                                                                   |
| ----------- | --------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------- |
| `verified`  | Возможность подтверждена на этой поверхности этой модели. | Непустые `evidence`; на модульных поверхностях — минимум один `test:` или `run:`. `source:`/`doc:` могут дополнять, но не заменять проверку. |
| `missing`   | Известный пробел, который нужно закрыть.                  | `evidence` с документированной причиной отсутствия (например, `doc:`). Блокирует `--check`.                                                  |
| `exception` | Принятое исключение с причиной и решением.                | `exception: EXC-NNN` из реестра + `evidence`. Не блокирует `--check`.                                                                        |
| `unknown`   | Доказательств нет. Стартовое состояние всей матрицы.      | Доказательств быть не должно. Блокирует `--check`.                                                                                           |

Ссылки на доказательства проверяются гейтом и тестами:

| Вид        | Формат                                                             | Что проверяется                                                                                                                                                                  |
| ---------- | ------------------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `matrix:`  | `matrix:docs/model-parity-1.2.json#A3004/demoSettings/information` | модель и capability существуют в матрице, id есть в группе.                                                                                                                      |
| `source:`  | `source:path/from/root.rs::symbol`                                 | файл существует, подстрока `symbol` в нём есть.                                                                                                                                  |
| `test:`    | `test:path/to/test.rs::test_name`                                  | то же; для поверхности это основной вид доказательства.                                                                                                                          |
| `doc:`     | `doc:docs/development.md::phrase`                                  | документ существует и содержит фразу.                                                                                                                                            |
| `run:`     | `run:docs/evidence/304-app-check-en-checks.txt::PASS phrase`       | строка из закоммиченного **лога прогона** в `docs/evidence/` (`*-checks.txt`, `*-uia.txt`, `*-gate-windows.txt`, `*.log`); обзорные документы и таблицы покрытия не принимаются. |
| `fixture:` | `fixture:core/data/file.json`                                      | файл существует.                                                                                                                                                                 |

Правила честности:

- **Не выдумывать верификацию.** Нет теста/прогона на модульной поверхности — `unknown`, а не
  `verified`; исходник сам по себе не доказывает, что возможность доступна пользователю.
- **`run:` — это только лог прогона.** Ссылка обязана указывать на файл в `docs/evidence/` с
  суффиксом `-checks.txt`/`-uia.txt`/`-gate-windows.txt`/`.log` и на конкретную строку `PASS`/`FAIL`.
  Обзорный `docs/evidence/304-appwindow-coverage.md` (таблица покрытия) — не прогон: если UIA для
  модели там «—», клетка остаётся `unknown` или подтверждается тестом, а не обзором.
- **`unknown` — это не «сломано».** Это «паритетный владелец ещё не принёс доказательство».
  Отчёт показывает объём, а не обвиняет продукт.
- **`missing` — явный пробел**, названный в коде/документе (например, «No core table exists»).
  Он не становится исключением по умолчанию.
- **Неопределённое — `unknown`, а не исключение.** Пункты плана «принять или доделать» (10
  неопределённых из §2) остаются `unknown`, пока решение не принято.
- **Гейт проверяет доступность, а не протокол.** Корректность кадров остаётся на `coreCoverage`
  и сессионных тестах; гейт не заменяет контракт сессии, UIA EN/RU и аппаратные прогоны.

## 5. Исключения

Принятые исключения живут только в [`model-parity-exceptions.md`](model-parity-exceptions.md).
`--check` падает, если:

- строка со `status: exception` называет id, которого нет в реестре;
- в реестре есть id, который не использует ни одна строка (исключение «висит»);
- модель, возможность или поверхность строки не входит в объявленный scope исключения.

Сейчас реестр использует 7 исключений (privacy серийников и peer-адресов, acknowledgement-only
`immersiveExperience`, read-only `windNoiseDetected` без поля в состоянии, две pilot-only
возможности). Каждое — с решением, причиной и ссылкой на источник.

## 6. Как заполнять

Порядок для parity/owner-работы:

1. Получить список блокирующих строк:
   `python scripts/model_parity_surfaces.py --report --json` (или `--report` без `--json`).
2. Взять строку из `gaps`, например `A3959/batteryLevelLeft/cli`. Найти/добавить проверку:
   интеграционный тест CLI (`cargo test --locked -p openscq30-cli --test device`), тест пилота
   (`desktop/src/pilot/*`), либо закоммиченный прогон (`docs/evidence/*`). Для `run:` берите лог
   (`*-checks.txt`/`*-uia.txt`/`*-gate-windows.txt`) и копируйте строку `PASS`/`FAIL`, а не обзорный
   документ. Для legacy-референса достаточно записи `demoSettings` в матрице.
3. Записать строку в `docs/model-parity-surfaces.json`:
   `"cli": {"status": "verified", "evidence": ["test:cli/tests/device.rs::the_test_name"]}`.
4. Если возможность не должна приводиться к паритету — добавить строку в реестр исключений
   (все шесть колонок и scope) и поставить `status: exception` с этим id **во все** строки,
   которые оно покрывает. Исключение без использования и использование без исключения — ошибки.
5. Прогнать `python -m unittest scripts.tests.test_model_parity_surfaces -v` и
   `python scripts/model_parity_surfaces.py --check`. Оба должны быть зелёными для закрытия.
6. Если матрица `model-parity-1.2.json` изменилась, обновить `capabilities`/`backend` тем же
   изменением: тест дрейфа укажет точную модель и строку.
7. Готовый пример такого заполнения — [`model-parity-fill-a3954.md`](model-parity-fill-a3954.md):
   A3954, 56 клеток на `desktop-pilot`/`cli`, только существующие `test:`/`run:`
   доказательства, остаток `unknown` с причинами. Второй пример — заполнение batch 2 на восьми
   моделях одним паттерном ([`model-parity-fill-batch2.md`](model-parity-fill-batch2.md)):
   семейные тесты пилота и `cli/tests/device.rs`, 94 клетки. Третий — batch 3 на семи моделях
   трёх семейств ([`model-parity-fill-batch3.md`](model-parity-fill-batch3.md)): separate
   identity, dual state и Sleep A30, 171 клетка. Четвёртый — batch 4 на шести моделях четырёх
   семейств ([`model-parity-fill-batch4.md`](model-parity-fill-batch4.md)): paired A3388,
   single-with-peers A3040, dual-state A3948/A3945 и DRC separate-identity A3931/A3935,
   174 клетки. Пятый — batch 5 на шести моделях трёх семейств
   ([`model-parity-fill-batch5.md`](model-parity-fill-batch5.md)): dual-with-peers
   A3330/A3876/D1101, separate-identity A3951 и single-with-peers A3035/A3062, 216 клеток.
   Шестой — batch 6 на шести моделях двух семейств
   ([`model-parity-fill-batch6.md`](model-parity-fill-batch6.md)): dual-state DRC
   A3933/A3939 и dual-with-peers A3953/A3936/A3968/A3959, 288 клеток; суб-режимы Sound modes
   остаются `unknown` на пилоте у шестибайтовых семейств, потому что их страница рисует только
   плитки. Седьмой — batch 7 на шести моделях двух семейств
   ([`model-parity-fill-batch7.md`](model-parity-fill-batch7.md)): dual-state A3952/A3947 и
   dual-with-peers A3955/A3957/D1202/D1202C, 351 клетка; у страницы Sound modes пилота те же
   плитки без суб-режимов, у D1202/D1202C остаются продуктовые гэпы `realTimeAdaptiveNoiseCanceling`
   и `spatialAudioMode`, а A3947 — `autoPlayPause`. Восьмой пример —
   [`model-parity-wave1.md`](model-parity-wave1.md): продуктовый PR паритета, который не
   заполняет существующими тестами, а реализует информационные возможности (`isCharging*`,
   `hostDevice`, `twsStatus`) в ядре, каталоге и пилоте и приносит на них собственные `test:`
   ядра, CLI и пилота. Повторяйте структуру и таблицы оттуда.

Чего не делать: не ставить `verified` по чтению кода для `desktop-pilot`/`cli`; не писать
`unknown` со ссылками «на всякий случай»; не заводить исключение ради зелёного гейта без решения
владельца.

## 7. Как запускать

```sh
# Сводка пробелов и готовности; exit 0 при валидном документе (advisory).
python scripts/model_parity_surfaces.py --report
python scripts/model_parity_surfaces.py --report --json

# Гейт: exit 1, пока есть unknown/missing без исключения.
python scripts/model_parity_surfaces.py --check

# Тесты схемы, доказательств, исключений и дрейфа матрицы.
python -m unittest scripts.tests.test_model_parity_surfaces -v
```

Коды выхода: `0` — успех (`--report` — всегда при валидном документе, `--check` — только при
зелёной матрице); `1` — `--check` нашёл блокирующие строки; `2` — сломан документ, матрица или
реестр исключений.

**CI.** В `.github/workflows/lint.yml` шаг `--report` добавлен как **advisory**: он печатает
готовность и exit 0, поэтому не роняет PR и не создаёт ложного зелёного. `--check` намеренно не
включён падающим job'ом, пока матрица не заполнена: baseline честно красный. Когда `--check`
станет зелёным, gate policy — перевести его в обязательный CI-job отдельным PR.

## 8. Текущий отчёт

На базе `f240a5537` после wave 3
([`model-parity-wave3-controls.md`](model-parity-wave3-controls.md), `Refs #312`/`#372`);
до него — wave 2, wave 1 и batch 7
([`model-parity-fill-batch7.md`](model-parity-fill-batch7.md), `Refs #312`), batch 6
([`model-parity-fill-batch6.md`](model-parity-fill-batch6.md)), batch 5
([`model-parity-fill-batch5.md`](model-parity-fill-batch5.md)), batch 4
([`model-parity-fill-batch4.md`](model-parity-fill-batch4.md)), batch 3
([`model-parity-fill-batch3.md`](model-parity-fill-batch3.md)), batch 2
([`model-parity-fill-batch2.md`](model-parity-fill-batch2.md)) и заполнение A3954
([`model-parity-fill-a3954.md`](model-parity-fill-a3954.md)):

| Метрика                               |                                  Значение |
| ------------------------------------- | ----------------------------------------: |
| Моделей / возможностей                | 40 / 1136 (1131 настройка + 5 прикладных) |
| Строк (возможность × поверхность)     |                                      3403 |
| `verified`                            |                             3231 (94,9 %) |
| `exception`                           |                               126 (3,7 %) |
| `missing`                             |                                 2 (0,1 %) |
| `unknown`                             |                                44 (1,3 %) |
| Готовность (`verified` + `exception`) |                  3357 / 3403 = **98,6 %** |

По поверхностям:

| Поверхность       | verified | missing | exception | unknown |
| ----------------- | -------: | ------: | --------: | ------: |
| `release-desktop` |     1134 |       0 |         2 |       0 |
| `desktop-pilot`   |     1048 |       2 |        62 |      24 |
| `cli`             |     1049 |       0 |        62 |      20 |

Исторические точки: снимок `682dde797` (до заполнения A3954) — 1494 `verified`, 126 `exception`,
113 `missing`, 1670 `unknown`, готовность 47,6 %; по поверхностям `desktop-pilot` 195/62/62/817,
`cli` 165/51/62/853. База `bbcd022e8` (после A3954) — 1550 `verified`, 1614 `unknown`, готовность
49,3 %; `desktop-pilot` 213/62/62/799, `cli` 203/51/62/815. База `029fab46f` (после batch 2) —
1644 `verified`, 1520 `unknown`, готовность 52,0 %; `desktop-pilot` 259/62/62/753, `cli`
251/51/62/767. База `074510ccd` (после batch 3) — 1815 `verified`, 1349 `unknown`, готовность
57,0 %; `desktop-pilot` 337/62/62/675, `cli` 344/51/62/674. База `78f3ed851` (после batch 4) —
1989 `verified`, 1175 `unknown`, готовность 62,2 %; `desktop-pilot` 419/62/62/593, `cli`
436/51/62/582. База `5229bc741` (после batch 5) — 2205 `verified`, 959 `unknown`, готовность
68,5 %; `desktop-pilot` 524/62/62/488, `cli` 547/51/62/471. База `25c94331f` (после batch 6) —
2493 `verified`, 671 `unknown`, готовность 77,0 %; `desktop-pilot` 659/62/62/353, `cli`
700/51/62/318. База `d63e75b67` (после batch 7) — 2844 `verified`, 320 `unknown`, готовность
87,3 %; `desktop-pilot` 815/62/62/197, `cli` 895/51/62/123. База `3bbed5555` (после wave 1) —
3033 `verified`, 113 `missing`, 131 `unknown`, готовность 92,8 %; `desktop-pilot` 926/62/62/86,
`cli` 973/51/62/45. База `511e0094f` (после wave 2) — 3105 `verified`, 41 `missing`,
131 `unknown`, готовность 94,9 %; `desktop-pilot` 962/26/62/86, `cli` 1009/15/62/45.

Batch 2 заполнил **94 клетки** на восьми single-state моделях: A3004, A3005, A3033 (singleState /
singleWithPeers), A3027, A3028, A3029, A3030 (ambient family) и A3116 (preset table) — 46 на
`desktop-pilot` и 48 на `cli`. Все клетки — `verified` по `test:`-доказательствам: существующим
тестам пилота и CLI, где они уже называли модель, плюс test-only тесты, добавленные этим PR
(продукт не менялся). Остаток восьми моделей — 35 клеток: 15 `isCharging`, 4 `autoPowerOff` у
A3028/A3029, 2 клетки пользовательской кривой A3116 на пилоте и 14 `missing`
`presetEqualizerProfile`; причины — в [`model-parity-fill-batch2.md`](model-parity-fill-batch2.md) §4.

Batch 3 заполнил **171 клетку** на семи моделях трёх семейств: separate-identity A3031, A3909,
A3926, A3930, dual-state A3944, A3949 и Sleep A30 D1301 — 78 на `desktop-pilot` и 93 на `cli`.
Все клетки — `verified` по `test:`-доказательствам: пяти семейным test-only тестам CLI и
четырём test-only тестам пилота, добавленным этим PR, плюс уже существующим тестам, где они
называют модель (A3909 preset, D1301 alarms/timer/prompts); продукт не менялся, исключений не
добавлено. Остаток семи моделей — 49 клеток: 24 `isCharging` (шесть моделей, флаг не декодируется),
5 `twsStatus` на пилоте (окно не рисует information-строку TWS), 7 `hostDevice` (5 на пилоте,
2 на CLI у A3926/A3930 — shared-декодер ставит `None`), 2 `batteryLevelLeft` A3909, по 1
`presetEqualizerProfile` и `volumeAdjustments` A3909 на пилоте (нет имён пресетов в ядре; пара
захвачена disconnected) и 9 `missing` (8 `presetEqualizerProfile` + 1 `noiseCanceling` D1301);
причины — в [`model-parity-fill-batch3.md`](model-parity-fill-batch3.md) §4.

Batch 4 заполнил **174 клетки** на шести моделях четырёх семейств: paired A3388 (dualWithPeers),
single-with-peers A3040, dual-state A3948 и A3945, DRC separate-identity A3931 и A3935 — 82 на
`desktop-pilot` и 92 на `cli`. Все клетки — `verified` по `test:`-доказательствам: четырём
test-only тестам CLI и трём test-only тестам пилота, добавленным этим PR, плюс существующему
семейному тесту пилота для ambient-режимов A3931/A3935; продукт не менялся, исключений не
добавлено. Остаток шести моделей — 81 клетка: 63 `unknown` (10 `hostDevice`, 16 `isCharging*`,
24 кнопки A3931/A3935 — в захвате все disabled, 2 `touchTone` A3388, 2 `singlePress` и 4
manual-уровня A3040, 5 `twsStatus` на пилоте) и 18 `missing` (12 `presetEqualizerProfile` +
6 A3040 sub-полей); причины — в [`model-parity-fill-batch4.md`](model-parity-fill-batch4.md) §4.

Batch 5 заполнил **216 клеток** на шести моделях трёх семейств: dual-with-peers A3330, A3876 и
D1101, separate-identity A3951, single-with-peers A3035 и A3062 — 105 на `desktop-pilot` и 111 на
`cli`. Все клетки — `verified` по `test:`-доказательствам: трём test-only тестам CLI и трём
test-only тестам пилота, добавленным этим PR; продукт не менялся, исключений не добавлено.
Остаток шести моделей — 68 клеток: 48 `unknown` (8 `hostDevice`, 4 `twsStatus` на пилоте, 2
`touchTone` A3330, 6 флагов зарядки A3951/A3062, 6 суб-настроек sound modes A3951, 8 manual-уровней
A3035/A3062, 4 `adaptiveNoiseCanceling`, 4 `singlePress`, 2 `autoPlayPause` A3035 и 4
`dolbyAudio`/`sideTone` A3062) и 20 `missing` (12 `presetEqualizerProfile` + 8
`noiseCancelingMode`/`windNoiseSuppression` A3035/A3062); причины — в
[`model-parity-fill-batch5.md`](model-parity-fill-batch5.md) §4.

Batch 6 заполнил **288 клеток** на шести моделях двух семейств: dual-state DRC A3933 и A3939,
dual-with-peers A3953, A3936, A3968 и A3959 — 135 на `desktop-pilot` и 153 на `cli`. Все клетки —
`verified` по `test:`-доказательствам: пяти test-only тестам CLI и трём test-only тестам пилота,
добавленным этим PR, плюс существующим `app_modes`-тестам, где они уже называют модель
(A3933/A3939/A3936/A3968 ambient); продукт не менялся, исключений не добавлено. Остаток шести
моделей — 74 клетки: 60 `unknown` (12 `hostDevice`, 24 флага зарядки, 6 `twsStatus` на пилоте,
12 суб-настроек шестибайтовых семейств A3936/A3968, 5 суб-настроек A3959 и 1
`windNoiseSuppression` A3953 — страница Sound modes пилота рисует только плитки и суб-режимы
общего четырёхбайтового блока) и 14 `missing` (12 `presetEqualizerProfile` + 2 суб-поля A3959);
причины — в [`model-parity-fill-batch6.md`](model-parity-fill-batch6.md) §4.

Batch 7 заполнил **351 клетку** на шести моделях двух семейств: dual-state A3952 (Liberty 3 Pro) и
A3947 (Liberty 4 NC), dual-with-peers A3955 (P40i), A3957 (Liberty 5) и D1202/D1202C (P31i и
R60i NC) — 156 на `desktop-pilot` и 195 на `cli`. Все клетки — `verified` по
`test:`-доказательствам: четырём test-only тестам CLI для отдельных моделей плюс семейному тесту
D1202/D1202C и трём test-only тестам пилота; существующие `app_modes`-тесты подтверждают
ambient-режимы всех шести, поэтому отдельных клеток они не добавляли. Продукт не менялся,
исключений не добавлено. Остаток шести моделей — 112 клеток: 77 `unknown` (24 флага зарядки,
10 `hostDevice`, 6 `twsStatus` на пилоте, 8 `manualNoiseCanceling` и 7
`adaptiveNoiseCanceling` — в основном плиточная страница Sound modes пилота, 4
`realTimeAdaptiveNoiseCanceling`/4 `spatialAudioMode` D1202/D1202C, 2 `autoPlayPause` A3947,
по 4 `windNoiseSuppression` и `transparencyMode`/`noiseCancelingMode` и остальные одиночные
суб-настройки) и 35 `missing` (12 `presetEqualizerProfile`, 16 суб-полей D1202/D1202C, 4 суб-поля
A3947 и 3 A3955 на пилоте); причины — в
[`model-parity-fill-batch7.md`](model-parity-fill-batch7.md) §4.

Wave 1 закрыл **189 клеток** продуктовой работой (первый PR паритета, который меняет продукт, а
не только добавляет тесты): `isCharging` девяти одиночных моделей (17 клеток: 9 пилота и 8 CLI —
у A3116 CLI был `verified` раньше), `isChargingLeft`/`isChargingRight` двадцати четырёх парных
моделей (96 клеток) и `hostDevice`/`twsStatus` (49 клеток: 22 CLI-клетки `hostDevice`, 27
пилотных `hostDevice` и 27 пилотных `twsStatus`). Ядро декодирует байты заряда и ведущего
наушника из уже закоммиченных состояний `core/data/*` по легаси-парсерам (`SingleBattery`,
`DualBattery`, `TwsStatus`), каталог публикует строки
`isCharging`/`isChargingLeft`/`isChargingRight`/`twsStatus`/`hostDevice`, а пилот показывает их
информационными строками страницы About. Новых команд записи нет: возможности остаются
read-only, как в легаси-окне; A3909/A3944 остаются без `hostDevice`, потому что их
легаси-регистрация не монтирует `tws_status`. Доказательства — `test:` ядра, CLI и пилота;
UIA EN/RU страницы About — `docs/evidence/parity-wave1-app-check-{en,ru}-{checks,uia}.txt`
(830 проверок на язык, 0 FAIL); готовность по поверхностям `desktop-pilot` 815→926 `verified`,
`cli` 895→973; `--check` красный на 244 строках вместо 433.
Подробности — в [`model-parity-wave1.md`](model-parity-wave1.md).

Wave 2 закрыл **72 клетки** продуктовой работой: `presetEqualizerProfile` 36 моделей на
`desktop-pilot` и `cli` (по 36 клеток). Таблицы фабричных пресетов перенесены в модульное ядро
(`core/crates/models/src/presets.rs`) дословно из легаси-регистраций; тест
`the_core_factory_tables_are_the_legacy_registrations` сравнивает их с легаси-таблицами
запись-в-запись. Клиентское правило `lib/src/client/equalizer.rs::factory_presets` читает
таблицы ядра для всех моделей (включая имена A3909 из общей легаси-таблицы имён), поэтому
каталог CLI и страница пилота не могут разойтись. Протокол и запись не менялись: это тот же
`ApplyQuickPreset`. Доказательства — `test:` ядра, CLI (точный список, запись и подтверждение
на каждой из 36 моделей) и пилота (доступность страницы и чипы всех семейств); готовность
`desktop-pilot` 926→962, `cli` 973→1009; `--check` красный на 172 строках вместо 244. A3909 на
пилоте остаётся `unknown`: захваченная пара сообщает наушники как не соединённые между собой,
и страница применяет правило one-earbud; имена пресетов при этом уже в ядре. Подробности — в
[`model-parity-wave2-presets.md`](model-parity-wave2-presets.md).

Wave 3 закрыл **126 клеток** продуктовой работой: управляемые группы звуковых режимов.
Ядро декодирует уже измеренные упакованные блоки A3035/A3040/A3062 (ручная и адаптивная силы
ANC, силы прозрачности, под-режимы и флаг ветра) и семибайтовый блок D1202/D1202C (включая
`realTimeAdaptiveNoiseCanceling`); общий каталог публикует `manualNoiseCanceling`,
`manualTransparency`, `noiseCancelingMode`, `transparencyMode`, `windNoiseSuppression`,
`multiSceneNoiseCanceling`, `realTimeAdaptiveNoiseCanceling`, `spatialAudioMode` D1202,
информационные `adaptiveNoiseCanceling`/`singlePress` и уже реализованные `autoPlayPause`,
`dolbyAudio`, `sideTone`, `touchTone`; запись — один `06 81` из свежего состояния и
подтверждение свежим чтением. Страница Sound modes пилота публикует строки подтверждённых
под-режимов (select, range, toggle) из каталога, а страница About — информационные строки.
`spatialAudioMode` D1202 получил отдельную возможность `spatial_audio_mode_write`; A3028
принимает документированный 70-байтный пакет как базовое состояние, но `autoPowerOff` по нему
не публикуется. Доказательства — `test:` ядра, CLI и пилота; UIA EN/RU —
`docs/evidence/parity-wave3-app-check-{en,ru}-{checks,uia}.txt`; готовность `desktop-pilot`
962→1048, `cli` 1009→1049; `--check` красный на 46 строках вместо 172. Подробности — в
[`model-parity-wave3-controls.md`](model-parity-wave3-controls.md).

`missing` по причинам после wave 3: флаг `noiseCanceling` D1301 — 1, карточки Comfort/Power в
обзоре пилота — 1. `unknown` остатка 44 — это кнопки A3931/A3935 (исключение владельца),
`autoPowerOff` A3028/A3029 без захвата 67-байтного состояния на модульной поверхности,
под-режимы A3951 без сессионной команды, A3954 `airplaneMode`/`windNoiseSuppression`,
захват A3909 с соединённой парой, пользовательская кривая A3116 на пилоте и одиночные
семейные гэпы; примеры разобранного остатка — в
[`model-parity-wave3-controls.md`](model-parity-wave3-controls.md) §4 и §7.

## 9. Почему гейт блокирует R1–R8 и Ф0

- Дедупликация удаляет legacy-поверхности (`lib/src/devices`, legacy-контроллер `desktop/`,
  legacy CLI-слой). После этого единственной реализацией остаются модульное ядро, пилот и CLI.
  Пока не доказано, что каждая возможность легаси подтверждена на новых поверхностях, удаление
  кода — это молчаливое удаление пользовательских возможностей ради метрики product-строк.
- План §3 разрешает до закрытия гейта только то, чья нейтральность доказывается существующими
  golden/parity-тестами: снятие стенда, разрезание god-файлов, извлечение UI, общие фикстуры,
  слияния внутри `core`, Ф0. Для 244 строк нейтральность сейчас не доказана — гейт не даёт
  превратить «нет доказательства» в «наверное, нейтрально».
- `release-desktop` колонка фиксирует референс. `missing` в пилоте/CLI — это конкретные
  возможности, которые после слияния клиентов исчезнут у пользователя. `exception` — явно
  принятые потери, а не забытые. Без обоих списков R1–R8 меняют видимое поведение вслепую.
- Ф0 сам по себе разрешён (развязка без изменения поведения), но его приёмка требует зелёного
  гейта: план §2 называет критерием выхода зелёную матрицу 40 моделей на обеих поверхностях плюс
  UIA EN/RU на виртуальном A3954. UIA-прогон и аппаратные прогоны этот гейт не заменяет.

## 10. Ограничения и риски

- **Референс — наблюдение, не UIA.** `release-desktop` `verified` опирается на записанный
  legacy-деморежим матрицы и исходники окна; отдельного UIA-прогона по каждой модели/настройке
  нет и не заявляется.
- **Ссылки — текстовые якоря.** Переименование теста/символа/фразы ломает доказательство
  намеренно: гейт требует обновить ссылку, а не тихо теряет проверку.
- **Первый снимок консервативен.** Возможность может быть реализована, но оставаться `unknown`,
  пока нет теста/прогона. Это не значит, что она сломана; это значит, что доказательство ещё не
  принесено.
- **Гейт не заменяет:** протокольные эталоны `coreCoverage`, контракт сессии #137, UIA EN/RU
  (критерий #142), аппаратные прогоны владельца (#275/#277) и таблицу покрытия AppWindow.
- **Матрица — вход, а не копия.** Любое изменение `model-parity-1.2.json` обязано прийти вместе с
  обновлением surface-матрицы; тест дрейфа называет модель и строку.
- **Не всё из плана §2 ещё актуально.** Гапы плана сверены с кодом: быстрые пресеты, миграция
  профилей и живая тема уже реализованы и не записаны как `missing`; открытые гапы оставлены
  явно. Если код изменится, evidence-ссылки снова покажут это первыми.

## 11. Ссылки

- План дедупликации (редакция от 2026-12-11, в репозиторий не входит; задача #312) — §2–§3:
  входные условия и гейт реализации.
- [Baseline дедупликации](dedup-baseline.md) — числа и зелёный гейт до изменений.
- [Пример заполнения A3954](model-parity-fill-a3954.md) — методика, доказательства, остаток.
- [Пример заполнения batch 2](model-parity-fill-batch2.md) — восемь моделей, семейные тесты,
  готовность 52,0 %.
- [Пример заполнения batch 3](model-parity-fill-batch3.md) — семь моделей трёх семейств,
  171 клетка, готовность 57,0 %.
- [Пример заполнения batch 4](model-parity-fill-batch4.md) — шесть моделей четырёх семейств,
  174 клетки, готовность 62,2 %.
- [Пример заполнения batch 5](model-parity-fill-batch5.md) — шесть моделей трёх семейств,
  216 клеток, готовность 68,5 %.
- [Пример заполнения batch 6](model-parity-fill-batch6.md) — шесть моделей двух семейств,
  288 клеток, готовность 77,0 %.
- [Пример заполнения batch 7](model-parity-fill-batch7.md) — шесть моделей двух семейств,
  351 клетка, готовность 87,3 %.
- [Wave 1: информация устройства](model-parity-wave1.md) — продуктовый PR: 189 клеток,
  `isCharging*`, `hostDevice` и `twsStatus` в ядре, каталоге и пилоте, готовность 92,8 %.
- [Wave 2: пресеты эквалайзера](model-parity-wave2-presets.md) — продуктовый PR: 72 клетки,
  таблицы пресетов 36 моделей в ядре, `presetEqualizerProfile` в каталоге и пилоте,
  готовность 94,9 %.
- [Wave 3: управляемые группы](model-parity-wave3-controls.md) — продуктовый PR: 126 клеток,
  упакованные блоки A3035/A3040/A3062 и блок D1202/D1202C в ядре и каталоге, строки
  под-режимов страницы Sound modes пилота, готовность 98,6 %.
- [Матрица переноса моделей](model-parity-1.2.json) · [описание](model-parity-1.2.md).
- [Приёмка паритета 40 моделей](model-parity-1.2-acceptance.md).
- [Принятые исключения](model-parity-exceptions.md).
