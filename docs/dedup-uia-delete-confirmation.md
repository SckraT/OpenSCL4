# B. Подтверждённые постусловия UIA для удаления профиля, пресета и Forget

**База:** `b908379b51e6a5de930a3a8d9981420698b3dd81` (`master` после F4, PR #419).
**Ветка:** `audit/b-uia`, worktree `D:\OpenSCL4-wt\audit-b-uia`.
**PR:** draft, base `master`, `Refs #312`; коммит `test(uia): require confirmed deletion postconditions (#312)`.
**Объём:** `scripts/pilot-app-check.ps1`, новый `scripts/uia-postconditions.ps1`, новый
`scripts/tests/test_uia_delete_confirmation.py`, этот документ. Product-код, Slint, UI-kit,
`desktop/`, `lib/`, `docs/evidence/` и `docs/images/` не менялись; локальный план и
`docs/dedup-baseline.md` не трогались.

## 1. Причина ложных успехов

`Wait-Tree-Condition` при таймауте возвращает последнее прочитанное дерево — так же, как при
успехе. Проверки удаления выбрасывали результат ожидания:

```powershell
$null = Wait-Tree-Condition { param($tree) $tree -notmatch ... } 10
Start-Sleep -Milliseconds 400
$tree = Read-Tree
Check ... ($tree -match ...)
```

Из-за этого результат ожидания нельзя было отличить от таймаута. После закрытия крестиком и
`Cancel` проверялось только наличие записи в одном дереве (а не закрытие диалога): при открытом
диалоге фоновая страница могла всё ещё присутствовать в дереве, и проверка «запись осталась»
проходила. После подтверждения отсутствие удалённой записи проверялось в одном viewport
(`Read-Tree`, `Scroll-Window 2`, `Test-ScrolledTree ... 6`). Запись ниже сгиба, другая страница,
пустое/недоступное дерево или незакрывшийся диалог могли дать ложный `PASS`. `Open-ConfirmDeleteDialog`
после повторных открытий ждал только заголовок, но не описание с именем выбранного объекта.

## 2. Helper подтверждённого постусловия

Новый файл `scripts/uia-postconditions.ps1` подключается из `pilot-app-check.ps1` через
dot-source. Он не меняет семантику существующего `Wait-Tree-Condition`: остальные вызовы
`Wait-Tree-Condition` в сценарии (закрытие Save profile/Create preset, редактор пресета, ожидания
подключения и т. п.) не тронуты.

### `Wait-Tree-Confirmed`

Ждёт условие на дереве и возвращает `{ Confirmed, Tree, Error }`. Условие проверяется только на
непустом дереве; исключение чтения дерева или условия перехватывается и не считается успехом.
Таймаут, пустое дерево, недоступное дерево и исключение дают `Confirmed = $false`. Вызывающий код
обязан проверить `.Confirmed`; молчаливое `$null = ...` для этих ожиданий не используется.

### `Read-FullPageTree`

Собирает наблюдения за всю прокручиваемую страницу: сначала прокручивает вверх и проверяет
`-TopPattern` (до трёх попыток), затем до 60 шагов по одному колесу вниз, на каждом шаге читает
дерево и накапливает его в `Tree`. `Complete = $true` только если каждое чтение было непустым и
дерево `StableReads` (по умолчанию 5) раз подряд не изменилось у нижней границы. Пустое дерево,
исключение чтения и исчерпание лимита шагов дают `Complete = $false` и заполненный `Error`;
неполное сканирование не может стать успехом. Накопленное дерево используется и для проверки
наличия (панель, пустое состояние, оставшаяся запись), и для проверки отсутствия (совпадение в
любом месте прокрутки означает, что запись реально ещё есть).

### `Test-DeletionPostcondition`

Проверяет совокупность по накопленному дереву: непустое дерево, отсутствие заголовка диалога,
все `RequiredPatterns` (страница, целевая панель/пустое состояние, оставшаяся запись) и ни одного
`AbsentPatterns` (точные имена строки/меню удалённой записи). Возвращает `{ Passed, HasTree,
DialogOpen, Missing, Remaining }` — неуспех объясняет, какое условие не выполнено. Шаблоны — те же
локализованные тексты, что использует сценарий; регулярные выражения экранируются в вызывающем коде.

## 3. Что теперь проверяется

Для всех трёх диалогов (`Delete profile`, `Delete preset`, `Forget`) сохранены прежние проверки
существования объекта до удаления, выбранного объекта (меню/кнопка карточки, точное описание
диалога), фокуса (`Cancel`, Tab до действия), подтверждения Enter/вызовом действия, отмены Space/
вызовом и закрытия крестиком. Все вызовы `Open-ConfirmDeleteDialog` теперь передают
`-Description`; helper ждёт и заголовок, и точное описание выбранного объекта (имя/MAC), поэтому
повторное открытие не может быть подтверждено диалогом для другого объекта.

После любого закрытия (крестик, `Cancel`/Space, Enter) проверка `.Confirmed` подтверждает, что
диалог действительно исчез из дерева, а не что ожидание истекло. Для отмены/крестика затем
`Wait-ScrolledTree` снова находит запись в дереве (прокручивая от верха), поэтому открытый диалог
или уехавшая страница не дают пройти проверке «запись осталась». Прежние `Start-Sleep` после этих
ожиданий удалены.

После подтверждения:

1. `.Confirmed` ждёт исчезновения заголовка диалога.
2. Сценарий уходит на другую страницу через sidebar и возвращается на ожидаемую (для
   релизного/пилотного `Forget` — Settings → My devices; для профиля — My devices → Equalizer;
   для пресета — My devices → Quick presets). Промежуточная страница проверяется по её
   заголовку-описанию.
3. `Read-FullPageTree -TopPattern <описание страницы>` подтверждает, что открыта именно ожидаемая
   страница (верх страницы), и читает её от верха до низа.
4. `Test-DeletionPostcondition` требует:

    | Сценарий                             | Обязательные шаблоны                                                                         | Отсутствующие шаблоны                                                         |
    | ------------------------------------ | -------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------- |
    | Delete profile, release              | описание Equalizer; `My profiles`; пустое состояние «Save the current sound…»                | `name='312 profile'` и `name='More for “312 profile”'`                        |
    | Delete profile, pilot library        | описание Equalizer; `My profiles`; строка и меню оставшегося `304 road`                      | `name='304 alt'` и `name='More for “304 alt”'`                                |
    | Delete preset, release/pilot library | описание Quick presets; кнопка `Create preset`; пустое состояние «Your sound, in one preset» | `Text name='<имя пресета>'` и `name='More actions for <имя пресета>'`         |
    | Forget, release                      | описание My devices                                                                          | `Button name='Forget device'` и `SOUNDCORE · A3954`                           |
    | Forget, pilot main                   | описание My devices; оставшаяся `Space One Pro · test` (в отдельной проверке)                | `Text name='Space One Pro'` (точное имя, не подстрока `Space One Pro · test`) |

    Дополнительно те же условия требуют отсутствия заголовка диалога во всех собранных снимках.
    Поэтому открытый диалог, несостоявшееся удаление, скрытая прокруткой запись, другая страница и
    пустое/недоступное дерево дают FAIL, а не PASS.

5. Для `Forget` в основном пилотном сценарии после подтверждения дополнительно проверяется
   отключённое соединение и сохранённые чужие записи: после `Scroll-Top` число кнопок `Forget device`
   остаётся 3, остаётся `Space One Pro · test`, а полный скан не находит `Text name='Space One Pro'`.

До подтверждения по-прежнему проверяются `Assert-ConfirmDialogLayout` (тексты, 520 px, фокус,
Tab `Cancel` → действие, Enter на действии), `Focus-Named` для `Cancel` и точное описание при
повторном открытии. `Wait-Tree-Condition` вне этих сценариев не менялся; аудит аналогичных мест
ограничен тремя destructive-подтверждениями и их Cancel/Close/Enter/Space/reopen путями.

## 4. Отрицательные тесты и контролируемые мутации

Изолированные тесты helper'а: `scripts/tests/test_uia_delete_confirmation.py` (10 тестов; входят
в общий `python -m unittest discover -s scripts/tests`). Каждый тест запускает `pwsh` с
dot-source helper'а и подставляет управляемые чтения дерева/прокрутки:

- `Wait-Tree-Confirmed` подтверждает только после наблюдения всего условия; открытый диалог,
  пустое/пробельное дерево и исключение чтения дают `Confirmed = false` (не таймаут-успех);
- `Read-FullPageTree` накапливает все шаги, находит запись только ниже первого viewport (при этом
  проверка только по верхнему снимку проходит, а полный скан — нет), а пустое дерево, исключение
  и исчерпание лимита шагов дают `Complete = false`;
- `Test-DeletionPostcondition` проходит для полного положительного набора и падает для пяти
  отрицательных случаев: открытый диалог; действие не удалило запись; открыта другая страница;
  отсутствует панель/пустое состояние; пустое дерево;
- отдельный тест проверяет синтаксический разбор обоих PowerShell-файлов парсером PowerShell, а
  также наличие helper-вызовов и `-Description` в сценарии.

Контролируемые мутации helper'а (каждая применялась к `scripts/uia-postconditions.ps1` по одной,
затем файл восстанавливался из исходных байт; `restored True`):

| Мутация                                     | Поймана тестами                                                                                                                              |
| ------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------- |
| убрать проверку открытого диалога           | `test_negative_cases (dialog_open)`                                                                                                          |
| убрать проверку отсутствия удалённой записи | `test_negative_cases (not_deleted)`, `test_record_only_below_the_fold_is_found_by_the_full_page_scan`                                        |
| оставить в скане только верхний снимок      | `test_record_only_below_the_fold_is_found_by_the_full_page_scan`, `test_scan_accumulates_every_scroll_step_and_completes_at_a_stable_bottom` |
| убрать проверку обязательных шаблонов       | `test_negative_cases (another_page, missing_panel_or_empty_state, empty_tree)`                                                               |
| считать таймаут подтверждением              | `test_a_dialog_that_stays_open_is_never_confirmed`, `test_empty_and_unreadable_trees_are_never_confirmed`                                    |
| считать пустое дерево присутствующим        | `test_negative_cases`                                                                                                                        |

После восстановления исходника тесты снова зелёные; `git diff` не содержит следов мутаций.

## 5. UIA-проверка B

По указанию lead после обнаружения запущенного релизного прогона он был доведён до конца, но
дополнительные полные прогоны до интеграции A/B не запускались. Полная четырёхпрогонная приёмка
(pilot EN/RU и release EN/RU) и обновление `docs/evidence/312-*` / `docs/images/312-*` остаются для
B2 на `INTEGRATION_SHA` после merge A/B.

Выполненный целевой прогон:

```powershell
pwsh scripts/pilot-app-check.ps1 -Language en -ReleaseWindow `
  -OutDir D:\OpenSCL4-target\audit-b-uia-uia\release-en `
  -ExePath D:\OpenSCL4-target\audit-b-uia\debug\openscl4.exe -EvidenceSet 312
```

- **Бинарник:** `D:\OpenSCL4-target\audit-b-uia\debug\openscl4.exe`, SHA-256
  `6005F6A526874EE80B6634DFD7B76998FF90C93AE4E43495CB24C04CCE1CEEAB`; debug-сборка из
  этого дерева (`cargo build --locked -p openscq30-desktop --bin openscl4`, exit 0).
- **Хост:** Windows 11 Pro 10.0.26300, PowerShell 7.7.1, rustc/cargo 1.99.1, Python 3.11.15.
- **Результат:** `SUMMARY: PASS=329 FAIL=0 KEYBOARD-FOCUS-FAIL=0 OTHER-FAIL=0`,
  `PASSED: 329 checks`. Логи: `D:\OpenSCL4-target\audit-b-uia-uia\release-en\312-release-app-check-en-{checks,uia}.txt`,
  `console.log`; снимки — в том же каталоге (не коммитились).
- **Покрытие:** два confirm-прогона ReleaseWindow — `1280×820`, 100 %, light и `800×600`, 125 %,
  light: для каждого проверены Delete profile через крестик, Space на Cancel, Enter на Delete,
  повторное открытие диалога и страницы, полный скан и пустое состояние `My profiles`; Delete preset
  (крестик, Space на Cancel, Enter, пустое состояние пресетов); Forget через крестик, Cancel и Enter
  с повторным открытием My devices и полным сканом. Все новые проверки прошли.
- **Счётчики:** прежний F4 release EN — 313 проверок; добавлено по 8 проверок на confirm-прогон
  (3 profile + 3 preset + 2 Forget), итого 313 + 2×8 = 329. В B2 ожидаемо: release RU
  708 + 7×8 = 764 (при неизменном наборе проверок); pilot-счётчики нужно снять заново на
  интегрированном дереве.
- **Ограничение:** UIA гоняет только виртуальный транспорт `A3954`; реальные наушники и
  Bluetooth не проверялись. `-ReleaseWindow` — это релизное окно с legacy-контроллером (не тест
  легаси-ядра как такового); проверялись именно изменённые сценарии подтверждения.

## 6. Гейт

На дереве `audit/b-uia` (база `b908379b5`, только scripts/tests/docs):

| Команда                                                                                                        | Результат                                                                                                                   |
| -------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------- |
| `powershell`-парсер обоих `.ps1` (`[System.Management.Automation.Language.Parser]::ParseFile`)                 | 0 ошибок для `pilot-app-check.ps1` и `uia-postconditions.ps1`                                                               |
| `python -m unittest discover -s scripts/tests`                                                                 | 123 теста, OK (113 прежних + 10 новых)                                                                                      |
| `cargo fmt --all --check`                                                                                      | exit 0, вывода нет                                                                                                          |
| `cargo test --locked -p openscq30-lib -p openscq30-desktop`                                                    | 893 passed, 0 failed, 2 ignored (desktop lib 447; desktop интеграционные 2+1+6+21; lib 395+9+10+doc 1; 2 doc-tests ignored) |
| `cargo clippy --locked -p openscq30-lib -p openscq30-desktop --all-targets -- -D warnings`                     | exit 0, предупреждений нет                                                                                                  |
| `python scripts/model_parity_surfaces.py --check`                                                              | `model parity surface gate: green`                                                                                          |
| `cargo build --locked -p openscq30-desktop --bin openscl4` (`CARGO_TARGET_DIR=D:\OpenSCL4-target\audit-b-uia`) | exit 0; SHA-256 exe — `6005F6...CEEAB` выше                                                                                 |
| UIA release EN (целевой, см. §5)                                                                               | 329 PASS, 0 FAIL                                                                                                            |

Product-код не менялся, поэтому отдельные core-пакеты и Android не пересобирались.

## 7. Что осталось для B2 и риски

- **B2 (после merge A/B):** повторить четыре UIA-прогона на `INTEGRATION_SHA` (pilot EN/RU,
  release EN/RU), обновить `docs/evidence/312-*.txt` и `docs/images/312-*.png`, снять новые
  счётчики и приложить их к отчёту. Пилотные ветки (`main Forget`, `library Delete profile/preset`)
  в этой B-проверке реальным UIA не гонялись — они покрыты общим helper'ом, изолированными
  тестами и компиляцией/парсером; их первый реальный прогон — в B2.
- **Границы helper'а:** полный скан опирается на колесо мыши (`Scroll-Window 1`) и считает
  нижней границей `StableReads` неизменных деревьев; если прокрутка вообще перестанет работать,
  неизменное дерево будет похоже на дно. Обязательные `TopPattern`, панель/пустое состояние и
  отсутствие/наличие записи в накопленном дереве не дают молча пройти при пустом/недоступном
  дереве; лимит 60 шагов и пустые чтения дают `Complete = false`. Скан добавляет время
  confirm-прогонам (два прогона EN заняли несколько минут).
- **Слот UIA:** полные прогоны B2 запускать только последовательно и после сигнала lead; этот B
  не запускал параллельных UIA-прогонов и не менял закоммиченный набор evidence.
- **Риски продукта:** логика удаления/Slint не менялась; реальное поведение записи на устройство
  и реальный Bluetooth вне области этой проверки.
