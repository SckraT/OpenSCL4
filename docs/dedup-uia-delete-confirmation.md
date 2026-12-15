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
дерево и накапливает его в `Tree`. `Complete = $true` только если каждое чтение было непустым,
дерево `StableReads` (по умолчанию 5) раз подряд не изменилось **и** в нём есть явный
`-BottomPattern` — локализованный маркер низа/пустого состояния страницы, который виден только у
реального низа (или в любом месте короткой страницы, целиком помещающейся в окно). Пять одинаковых
деревьев сами по себе не доказывают, что прокрутка двигалась; маркер отличает короткую страницу от
неработающего колеса. Пустое дерево, исключение чтения, отсутствие маркера и исчерпание лимита
шагов дают `Complete = $false` и заполненный `Error`; неполное сканирование не может стать
успехом. Накопленное дерево используется и для проверки наличия (панель, пустое состояние,
оставшаяся запись), и для проверки отсутствия (совпадение в любом месте прокрутки означает, что
запись реально ещё есть). Маркер низа передаётся в каждом вызове: `Button name='Open file'` для
Equalizer, `Button name='Create preset'` для пустого Quick presets, заголовок/подпись пустого
состояния или карточки Add card для My devices.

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
3. `Read-FullPageTree -TopPattern <описание страницы> -BottomPattern <маркер низа>` подтверждает,
   что открыта именно ожидаемая страница (верх страницы), и читает её от верха до низа; без
   наблюдаемого маркера низа скан неполон (`Complete = false`).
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

Изолированные тесты helper'а: `scripts/tests/test_uia_delete_confirmation.py` (12 тестов; входят
в общий `python -m unittest discover -s scripts/tests`). Каждый тест запускает `pwsh` с
dot-source helper'а и подставляет управляемые чтения дерева/прокрутки:

- `Wait-Tree-Confirmed` подтверждает только после наблюдения всего условия; открытый диалог,
  пустое/пробельное дерево и исключение чтения дают `Confirmed = false` (не таймаут-успех);
- `Read-FullPageTree` накапливает все шаги, находит запись только ниже первого viewport (при этом
  проверка только по верхнему снимку проходит, а полный скан — нет), а пустое дерево, исключение
  и исчерпание лимита шагов дают `Complete = false`; отдельный тест на no-op `ScrollDown`
  показывает, что опасный сценарий (запись ниже viewport, маркер низа не появляется, проверка по
  верхнему снимку проходит) не даёт подтверждения: `Complete = false`; короткая страница с
  видимым маркером низа по-прежнему подтверждается;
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
| принять стабильное дерево без маркера низа  | `test_noop_scroll_cannot_prove_the_bottom_of_a_long_page`                                                                                    |

После восстановления исходника тесты снова зелёные; `git diff` не содержит следов мутаций.

## 5. UIA-проверка B и повторная приёмка B2

### 5.1. Предварительный прогон B до финального helper'а (история)

По указанию lead запущенный релизный прогон был доведён до конца, но дополнительные полные
прогоны до интеграции A/B не запускались. Это был один release EN-прогон:

```powershell
pwsh scripts/pilot-app-check.ps1 -Language en -ReleaseWindow `
  -OutDir D:\OpenSCL4-target\audit-b-uia-uia\release-en `
  -ExePath D:\OpenSCL4-target\audit-b-uia\debug\openscl4.exe -EvidenceSet 312
```

- **Бинарник:** `D:\OpenSCL4-target\audit-b-uia\debug\openscl4.exe`, SHA-256
  `1B8AE4692B26AD40A2BD22ED3097644C9DDB0D2A86FB1E8660C05947A90F43AE`; debug-сборка из
  ветки B.
- **Результат:** `SUMMARY: PASS=329 FAIL=0 KEYBOARD-FOCUS-FAIL=0 OTHER-FAIL=0`,
  `PASSED: 329 checks`. Логи: `D:\OpenSCL4-target\audit-b-uia-uia\release-en\312-release-app-check-en-{checks,uia}.txt`,
  `console.log`; снимки — в том же каталоге (не коммитились).
- **Почему это не приёмка B2:** прогон выполнен до финальной доработки helper'а
  (`BottomPattern`/защита от no-op прокрутки; mtime helper'а 10:36 MSK, коммит 11:03 MSK), а
  бинарник собран из ветки B, не из интегрированного дерева. 329 PASS здесь — исторический факт,
  не доказательство финального helper'а. Число 329 совпадает с release EN в B2, но это другой
  прогон: другой exe, другой helper и другое дерево.

### 5.2. Повторная приёмка B2 на `INTEGRATION_SHA`

**Код:** `INTEGRATION_SHA` = `64a67ba1090bc71f5cd896ea83471bd9da9f634d` (ветка `audit/integration`,
после merge A #432 и B #433). Product-код в B2 не менялся; evidence и документы — отдельный
последующий evidence-коммит поверх `INTEGRATION_SHA`.

**Бинарник:** `D:\OpenSCL4-target\audit-integration\frozen\openscl4.exe` — копия
`debug\openscl4.exe` после полного гейта; SHA-256
`B5F2464EA6AB2BC02FF249822799A21317C4A48B687787447590660CFDADDD74`, 118 322 176 байт. SHA
проверялся до и после каждого из четырёх прогонов и не менялся. Исходная debug-сборка из
`INTEGRATION_SHA` дала `00422FCE7159DE9203E48C63876B59BE1BE094D95DF4A3D9577C9FD7D73FC195`;
`cargo test` в полном гейте перелинковал exe в `B5F246...`, поэтому зафиксирована копия именно
итогового бинарника.

**Хост:** Windows 11 Pro 10.0.26300, дисплей 2560×1440 при 125 % (`AppliedDPI` = 120), PowerShell
7.7.1, rustc/cargo 1.99.1, Python 3.11.15.

Все четыре прогона выполнены строго последовательно, на одном exe, на виртуальном A3954, с
`-EvidenceSet 312` и изолированными `-OutDir`:

| Прогон     | Команда                       | Итог B2              | Checks / UIA (обновлённый набор 312)        |
| ---------- | ----------------------------- | -------------------- | ------------------------------------------- |
| pilot EN   | `-Language en`                | `PASSED: 892 checks` | `312-app-check-en-{checks,uia}.txt`         |
| pilot RU   | `-Language ru`                | `PASSED: 892 checks` | `312-app-check-ru-{checks,uia}.txt`         |
| release EN | `-Language en -ReleaseWindow` | `PASSED: 329 checks` | `312-release-app-check-en-{checks,uia}.txt` |
| release RU | `-Language ru -ReleaseWindow` | `PASSED: 764 checks` | `312-release-app-check-ru-{checks,uia}.txt` |

Во всех четырёх: `FAIL=0`, `KEYBOARD-FOCUS-FAIL=0`, `OTHER-FAIL=0`. Обновлены существующие
`docs/evidence/312-*` (8 логов) и `docs/images/312-*.png` (269 снимков, 45 относятся к
подтверждениям), а также `docs/evidence/312-gate-windows.txt`.

**Что это доказывает для helper'а B.** Финальный `scripts/uia-postconditions.ps1` реально проверен
UIA, а не только изолированными тестами: в пилотном прогоне прошли основная ветка Forget
(`Wait-Tree-Confirmed` на закрытии/удалении, полный скан `Read-FullPageTree` с маркером низа и
`Test-DeletionPostcondition`, включая отсутствие `Text name='Space One Pro'` и сохранение чужой
записи) и библиотечные ветки Delete profile/Delete preset (крестик, Cancel/Space, повторные
открытия, Enter, полный скан, пустые состояния и оставшийся профиль `304 road`). В release-матрице
все три диалога в каждом из 9 confirm-прогонов (2 EN + 7 RU) прошли через helper: крестик,
Cancel, повторное открытие, Enter, полный скан и постусловие удаления. В пилотном сценарии
счётчик вырос с 887 до 892 (+5 на язык), в release EN — с 313 до 329 (+16), в release RU — с 708
до 764 (+56), как и ожидалось от добавленных постусловий; старые 887/313/708 не являются
результатами B2.

**Ограничение:** см. §7 — UIA гоняет только виртуальный `A3954`; реальные наушники, Bluetooth и
аппаратный прогон не выполнялись. `-ReleaseWindow` — релизное окно с legacy-контроллером; B2
проверяет сценарии подтверждения, а не легаси-ядро как таковое.

## 6. Гейт

На дереве `audit/b-uia` (база `b908379b5`, только scripts/tests/docs):

| Команда                                                                                                        | Результат                                                                                                                   |
| -------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------- |
| `powershell`-парсер обоих `.ps1` (`[System.Management.Automation.Language.Parser]::ParseFile`)                 | 0 ошибок для `pilot-app-check.ps1` и `uia-postconditions.ps1`                                                               |
| `python -m unittest discover -s scripts/tests`                                                                 | 125 тестов, OK (113 прежних + 12 новых)                                                                                     |
| `cargo fmt --all --check`                                                                                      | exit 0, вывода нет                                                                                                          |
| `cargo test --locked -p openscq30-lib -p openscq30-desktop`                                                    | 893 passed, 0 failed, 2 ignored (desktop lib 447; desktop интеграционные 2+1+6+21; lib 395+9+10+doc 1; 2 doc-tests ignored) |
| `cargo clippy --locked -p openscq30-lib -p openscq30-desktop --all-targets -- -D warnings`                     | exit 0, предупреждений нет                                                                                                  |
| `python scripts/model_parity_surfaces.py --check`                                                              | `model parity surface gate: green`                                                                                          |
| `cargo build --locked -p openscq30-desktop --bin openscl4` (`CARGO_TARGET_DIR=D:\OpenSCL4-target\audit-b-uia`) | exit 0; SHA-256 exe — `1B8AE4...0F43AE` выше                                                                                |
| UIA release EN (предварительный, до финального helper; см. §5.1)                                               | 329 PASS, 0 FAIL; исторический, не приёмка B2                                                                               |
| UIA B2 на INTEGRATION_SHA: pilot EN/RU, release EN/RU (§5.2)                                                   | 892 / 892 / 329 / 764 checks, FAIL 0, KEYBOARD-FOCUS-FAIL 0, OTHER-FAIL 0; финальный helper реально проверен UIA            |

Product-код не менялся, поэтому отдельные core-пакеты и Android не пересобирались.

Повторная приёмка B2 на `INTEGRATION_SHA` прошла полный гейт: `cargo fmt --all --check`,
`cargo check --locked --workspace --all-targets`, core-тесты, `models --no-default-features`,
`protocol --test conformance`, `lib + desktop`, `cli --test device`, clippy пяти пакетов,
Python 125 тестов, parity `--report`/`--check` и `dedup_metrics.py --over 1500` — все exit 0.
Подробности и числа — в `docs/evidence/312-gate-windows.txt` и
`docs/dedup-f4-confirm-dialog.md` §5.

## 7. B2-итог, оставшиеся риски и границы

- **B2 выполнен** на `INTEGRATION_SHA`
  `64a67ba1090bc71f5cd896ea83471bd9da9f634d`: четыре последовательных UIA-прогона прошли на
  одном exe, включая пилотные ветки (`main Forget`, `library Delete profile/preset`) и
  release-матрицу; финальный helper реально проверен UIA; `docs/evidence/312-*` и
  `docs/images/312-*` обновлены. Открытого пункта «B2 осталось» больше нет.
- **Границы helper'а:** полный скан опирается на колесо мыши (`Scroll-Window 1`) и на то, что
  переданный `-BottomPattern` действительно является маркером низа (вызывающий код передаёт
  локализованные подписи нижних панелей/пустых состояний). No-op прокрутка без маркера даёт
  `Complete = false` (есть отрицательный тест); короткая страница с видимым маркером не ломается.
  Остаётся эвристика `StableReads`: она допускает остановку только вместе с маркером низа, но если
  сам маркер виден вверху длинной страницы (неверно выбранный маркер), доказательство низа было бы
  неполным — поэтому маркеры выбраны по нижним панелям/пустым состояниям. Пустое/недоступное
  дерево, лимит 60 шагов и отсутствие маркера дают `Complete = false`. Скан добавляет время
  confirm-прогонам (B2: release EN 9m 37s, release RU 17m 25s, пилоты ~17m 54s каждый).
- **Ограничения UIA:** только виртуальный транспорт `A3954`; реальные наушники, Bluetooth,
  применение записи на устройстве и аппаратный прогон не проверялись. `-ReleaseWindow` — это
  релизное окно с legacy-контроллером; проверялись именно изменённые сценарии подтверждения.
  UIA покрывает EN и RU; остальные языки — тест переводов.
- **Риски продукта:** логика удаления/Slint не менялась; реальное поведение записи на устройство
  и реальный Bluetooth вне области этой проверки.
