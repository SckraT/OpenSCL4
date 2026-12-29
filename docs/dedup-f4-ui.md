# F4. Аудит дублей UI-kit

Имена и шаблоны путей к снимкам в этом отчёте относятся к [архиву UIA](evidence/screenshots.md).

**База:** `20382600c6a56d4b3ce360be906ca1e1816728e2` (`origin/master` после R3a, R5 и R10).
**Ветка:** `codex/f4-ui-audit`, worktree `D:\OpenSCL4-wt\f4-ui-audit`.
**Объём:** только этот документ. `desktop/ui/**`, `desktop/src/**`, `scripts/**`, переводы, токены и
эталоны не менялись. UIA не запускался: изменение docs-only, видимые экраны и привязки не менялись.

Это аудит, а не рефакторинг. Числа строк в таблицах — оценки по коду базы; после реализации их надо
снять заново.

## 1. Вывод

UI-kit уже в основном дедуплицирован: `DialogFrame` один на 11 диалогов, `ProfileCurve` один на
пять мест, `Button`, `Panel`, `ScrollArea`, `Select`, `RangeSlider`, `Segmented`, `ModeTiles` —
общие компоненты. Крупного «второго UI-kit» в `desktop/ui/` нет.

Реальные повторы на базе:

1. **Три разрушительных подтверждения** (`ConfirmForgetDialog`, `DeleteProfileDialog`,
   `DeletePresetDialog`) построены по одной и той же оболочке: 520 px, закрытие, строка
   `Cancel` + опасное действие. Это единственный кандидат, который стоит вынести первым небольшим PR.
2. **Два пустых состояния** (`EmptyDevices`, `EmptyPresets`) повторяют центрированную раскладку
   «иконка — заголовок — пояснение — основное действие»: 27 общих строк из 37 и 44 (после trim). Различия
   видимые (размеры иконок и заголовков, отступы), поэтому вынос требует параметров, а не
   подмены одного вида другим. Оставить на второй PR или не выносить.
3. **Расчёты сеток** (5 мест) и **двухколоночные раскладки** (3 страницы с aside) по форме похожи,
   но различаются формулами, содержимым колонок и брейкпоинтами. Не выносить.
4. **Малые кривые** `ProfileCurve` и `EqualizerCurve` совпадают только блоком `Path` (viewbox
   600×100); геометрия, обводка, фон и размеры у них разные. `EqualizerChart` — отдельный
   интерактивный график, а `EqCurve` в `pilot.slint` принадлежит закрытому стенду. Не выносить.

Слова `ConfirmDialog`, `EmptyState`, `TwoColumns`, `Curve` из плана — рабочие имена групп, а не
идентификаторы в коде: на базе в `desktop/ui/` нет ни одного такого объявления (поиск по всем
`.slint`, а также по истории `desktop/ui` через `git log --all -S`). Ниже — их фактические аналоги.

**Рекомендуемый первый безопасный PR:** вынести одно объявление `ConfirmDialog` рядом с
`DialogFrame` и использовать его только для трёх разрушительных подтверждений. Не трогать
`DialogFrame`, `Button`, `app.slint` и остальные диалоги; сохранить экспортируемые имена
`ConfirmForgetDialog`, `DeleteProfileDialog`, `DeletePresetDialog`. Детали — в §4.

## 2. Карта имён плана

| Имя из плана  | Что реально есть на базе                                                                                          | Где                                                                                                                      |
| ------------- | ----------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------ |
| ConfirmDialog | `ConfirmForgetDialog`, `DeleteProfileDialog`, `DeletePresetDialog`, `LoadPresetDialog`; общая рамка `DialogFrame` | `pages/add_device.slint`, `pages/equalizer.slint`, `pages/presets.slint`                                                 |
| EmptyState    | `EmptyDevices`, `EmptyPresets` и текстовые пустые подсказки внутри панелей                                        | `pages/devices.slint:135-171`, `pages/presets.slint:147-190`, `pages/equalizer.slint:478-483,561-566`                    |
| TwoColumns    | Три локальные пары колонок с `MainColumn`/`AsideColumn`; не один компонент                                        | `pages/equalizer.slint:735-763`, `pages/settings.slint:352-374`, `pages/sections.slint:294-327`                          |
| Curve         | `ProfileCurve` (общая), `EqualizerCurve` (Overview), `EqualizerChart` (интерактивный), `EqCurve` (закрытый стенд) | `components/basics.slint:532-552`, `pages/overview.slint:334-348`, `pages/equalizer.slint:69-165`, `pilot.slint:371-406` |

## 3. Таблица кандидатов

| Кандидат / фактические файлы                                                                                                                                                                           | Дубли                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 | Выгода                                                                                                                                 | Риск                                                                                                                                                                                                                                                               | Что оставить / решение                                                                                                                                                                                                                                                                                                                                                  |
| ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **ConfirmDialog.** `pages/add_device.slint:344-368` (`ConfirmForgetDialog`), `pages/equalizer.slint:811-834` (`DeleteProfileDialog`), `pages/presets.slint:417-440` (`DeletePresetDialog`)             | 16 общих строк из 24–25 у трёх диалогов (после trim): `DialogFrame`, `dialog-width: 520px`, `close` и сброс состояния, `HorizontalLayout` с `alignment: end`/`spacing: 8px`, `Cancel`, опасная кнопка с `Icons.trash`. У `LoadPresetDialog` (`pages/presets.slint:392-415`) та же форма, но основное действие `Load`                                                                                                                                                                                                                                                  | Оценочно −20…−30 product-строк: одна оболочка подтверждения вместо трёх. Одно место для порядка кнопок и ширины                        | Средний: разрушительные `Actions.forget/eq-delete/preset-delete` и очистка `AppState` не должны измениться; UIA сейчас проверяет только Forget, а диалоги удаления профиля и пресета не покрыты. Добавляются проверки дерева доступности                           | **Вынести первым PR только три разрушительных диалога.** `LoadPresetDialog`, формы `SaveProfileDialog`/`CreatePresetDialog` с их inline-подтверждением замены и `ImportDialog` не трогать. Тексты, ширина 520, порядок `Cancel` → действие, `kind: danger` и icon `trash` остаются прежними                                                                             |
| **EmptyState.** `pages/devices.slint:135-171` (`EmptyDevices`), `pages/presets.slint:147-190` (`EmptyPresets`)                                                                                         | 27 общих строк из 37/44 (после trim): центрированные `Icon` → заголовок → пояснение → `Button`. Различия: иконка 56 vs 40 px, заголовок 24 vs 22 px, body vs small, `padding: 60px` vs `min-height: 320px`, «Add device» vs «Create preset» и разные действия                                                                                                                                                                                                                                                                                                         | Оценочно −15…−25 product-строк, но API из 7–10 свойств (`icon`, размеры, тексты, действие, отступы/минимум). Один визуальный контракт  | Низко-средний: это чистая визуальная разметка; легко получить сдвиг на пиксели. `EmptyDevices` экспортируется и проверяется headless-тестом; UIA не проверяет его тексты/иконки, а в пилотном сценарии этот экран недостижим (всегда есть виртуальная demo-запись) | **Не в первом PR.** Вернуться вторым шагом, если принимается параметризованный компонент, сохраняющий оба вида. Внутренние текстовые подсказки (`SavedProfiles`, `ExportBlock`, `PresetEditorDialog`, `AddDeviceDialog`, `Overview`, список устройств) и `ConnectionState` — не `EmptyState`, оставить                                                                  |
| **TwoColumns.** `pages/equalizer.slint:735-763`, `pages/settings.slint:352-374`, `pages/sections.slint:294-327`                                                                                        | Повторяется ветвление `if wide: HorizontalLayout` / иначе `VerticalLayout`, `spacing: 20px`, `width: parent.width - parent.spacing - aside.width`. Совпадает только формула aside у Equalizer и Settings: `max(280px, min(380px, parent.width * 0.34))`; у sections — `420px`/`0.36`. Брейкпоинты разные: `wide-page` 900 px × scale, `wide-section` 860 px × scale (`app.slint:44-45`)                                                                                                                                                                               | Почти нулевая: общего содержимого нет, параметризовать пришлось бы и ширину, и содержимое колонок                                      | Высокий: это все адаптивные страницы, их headless-тесты (`responsive_layout.rs`, `section_page_layout.rs`) и UIA #341; в Slint нет именованных слотов, а `@children` один                                                                                          | **Не выносить.** Оставить три локальные раскладки. `MainColumn`/`AsideColumn` из `sections.slint:10,169`, `equalizer.slint:664,726` и `AsideColumn` из `pages/settings.slint:268` не объединять по имени: разное содержимое, props и ширина. Overview-ряды (`overview.slint:547-582`) и две карточки пресетов (`presets.slint:226-232`) — другой смысл, не `TwoColumns` |
| **Curve.** `components/basics.slint:532-552` (`ProfileCurve`), `pages/overview.slint:334-348` (`EqualizerCurve`), `pages/equalizer.slint:69-165` (`EqualizerChart`), `pilot.slint:371-406` (`EqCurve`) | `ProfileCurve` и `EqualizerCurve` повторяют только `Path`: `fit: fill`, `viewbox 600×100`, `commands`, `stroke: Theme.primary`, `fill: transparent`. У `ProfileCurve` 72×30, inset 4 px, stroke 1.6, фон `Theme.container`, скругление и clip; у `EqualizerCurve` высота `70px * scale`, stroke 2.2, без фона. `EqualizerChart` рисует сетку, заливку, точки, подписи и принимает drag (`600×200`). `EqCurve` — точки по gains, а не `Path`                                                                                                                           | Единицы строк (≈ −5…0 за счёт новой обёртки). Генерация пути уже общая в Rust: `desktop/src/curve.rs` и `overview::curve`/`mini_curve` | Низкий по коду, но дорогой по проверке: UIA не видит геометрию `Path`; нужны скриншотные сравнения. Разные пропорции/обводка легко меняются при параметризации                                                                                                     | **Не выносить отдельным PR.** `ProfileCurve` уже правильная общая точка для пяти мест (`equalizer.slint:405,532,846`, `presets.slint:58,334`). `EqualizerChart` и `EqCurve` не сливать: разное назначение и данные; `pilot.slint` — закрытый стенд, не источник компонентов окна (`UI_KIT.md:34-36,329-330`)                                                            |
| **Расчёты ширины/сетки.** `pages/devices.slint:185-206`, `pages/add_device.slint:184-200`, `pages/overview.slint:297-322,528-545`, `components/modes.slint:90-109`                                     | Одинаковые выражения `columns = floor((width + gap) / min)`, `cell-width = (width - (columns - 1) * gap) / columns`, `height = ceil(count / columns) * (cell-height + gap) - gap`, расстановка `mod/floor`. Различия существенны: минимумы 270/150/156–170×scale/170×scale; `max-cell-width` только у QuickToggles; в Devices и QuickToggles считается дополнительная ячейка `+1`; в `add_device.slint:192` высота без `- gap`; `ModeTiles` включает 2 колонки только для 4 режимов при ширине < 560 px и не масштабирует высоту; у Shortcuts есть `count == 0 → 0px` | Оценочно −10…−15 строк при 4–5 файлах; helper из одной строки не окупает новую зависимость                                             | Средне-высокий: пиксельная раскладка, `ceil/floor`, масштаб; есть Rust-зеркала и тесты (`overview_layout.rs::grid_columns`, `accessibility.rs:1005`, UIA #341/#342), которые нельзя случайно рассинхронизировать                                                   | **Не выносить.** Оставить формулы на местах; ширины двухколоночных страниц тоже не выносить (см. TwoColumns). Общая арифметика возможна только как отдельная задача с headless-тестами на все пять сеток и без изменения `cell-height`/`- gap`                                                                                                                          |
| **Ширины диалогов и нижние строки.** `pages/add_device.slint`, `pages/equalizer.slint`, `pages/overview.slint`, `pages/presets.slint`                                                                  | `dialog-width: 520px` — 7 раз; `HorizontalLayout` с `alignment: end; spacing: 8px` — 8 нижних строк: 7 с `Cancel` + действие (включая `Import` и формы SaveProfile/CreatePreset) и одна — `AddDeviceDialog` с `Back`. Ещё 2 Done-строки — `Row` с `alignment: end` (LayoutDialog, QuickTogglesDialog); у PresetEditorDialog своя строка `Load current settings`/`Done` без `alignment: end`                                                                                                                                                                           | Включено в `ConfirmDialog` для трёх подтверждений. Универсальный `DialogActions` дал бы мало и размыл бы разные наборы кнопок          | Низкий-средний; но один компонент для форм, импорта, Layout, QuickToggles и трёх подтверждений потребовал бы свойств под каждый случай                                                                                                                             | Оставить `DialogFrame` и разметку форм/Import/Layout/QuickToggles как есть; общий `DialogActions` не вводить                                                                                                                                                                                                                                                            |
| **Пустые подсказки внутри панелей** (`equalizer.slint:478-483,561-566`, `presets.slint:350-355`, `add_device.slint:202-205,297-302`, `overview.slint:410-413`, `components/settings.slint:264-268`)    | Только текст `Text`/`BodyText`, без иконки и кнопки; контекст и условие разные                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        | Нет: свести к `EmptyState` значило бы добавить визуальный слой, которого сейчас нет                                                    | Изменился бы вид и, возможно, высота панели                                                                                                                                                                                                                        | Оставить текстом; не считать дублем `EmptyDevices`/`EmptyPresets`                                                                                                                                                                                                                                                                                                       |

## 4. Что именно дублируется в подтверждениях

| Диалог                | Файл и строки                    | `title` / `description`                                            | Состояние при закрытии    | Действие подтверждения                         |
| --------------------- | -------------------------------- | ------------------------------------------------------------------ | ------------------------- | ---------------------------------------------- |
| `ConfirmForgetDialog` | `pages/add_device.slint:344-368` | `Forget {}?`; описание зависит от `AppState.linux`                 | `confirm-forget-mac = ""` | `Actions.forget(mac)`, затем очистка           |
| `DeleteProfileDialog` | `pages/equalizer.slint:811-834`  | `Delete equalizer profile?`; имя в кавычках                        | `eq-deleting = ""`        | `Actions.eq-delete(profile)`, затем очистка    |
| `DeletePresetDialog`  | `pages/presets.slint:417-440`    | `Delete preset?`; имя и пояснение про текущие настройки            | `deleting-preset = ""`    | `Actions.preset-delete(preset)`, затем очистка |
| `LoadPresetDialog`    | `pages/presets.slint:392-415`    | `Load current settings`; подтверждение замены сохранённых значений | `loading-preset = false`  | `Actions.preset-load(preset)`, затем сброс     |

Все четыре наследуют `DialogFrame` (`pages/add_device.slint:9-53`): рамка, заголовок, описание,
крестик, ограничение ширины/высоты и фон уже общие. `close` в каждом экземпляре разный (какое
состояние очистить), а нижняя строка у трёх разрушительных диалогов буквально одна и та же:

```slint
HorizontalLayout {
    alignment: end;
    spacing: 8px;
    Button {
        text: @tr("Cancel");
        clicked => { /* очистить состояние */ }
    }
    Button {
        text: @tr("Delete"); // или Forget
        kind: ButtonKind.danger;
        has-icon: true;
        icon: Icons.trash;
        clicked => { /* действие; очистить состояние */ }
    }
}
```

`LoadPresetDialog` отличается основным действием (`kind: primary`, `Icons.download`, текст `Load`),
поэтому в первый PR его лучше не включать: это уже не разрушительное подтверждение, а замена
сохранённых значений, и такой же оболочкой его можно покрыть вторым шагом.

**Где ловушки, которые нельзя «унифицировать» молча:**

- У `ConfirmForgetDialog` описание зависит от ОС: `AppState.linux ? ... this computer ... : ... Windows ...`.
  Удаление пресета добавляет «Your current device settings will be kept.», удаление профиля —
  «Are you sure…». Эти тексты должны остаться в странице или передаваться из неё дословно, со
  всеми переводами и подстановками.
- `ConfirmForgetDialog` и `DeleteProfileDialog`/`DeletePresetDialog` имеют `dialog-width: 520px`;
  `DialogFrame` по умолчанию 680 px. Ширину нужно сохранить у экземпляров (или задать в
  `ConfirmDialog` как осознанный дефолт только для подтверждений).
- `close` (крестик и, если есть, отмена) должен очищать именно то поле, что и раньше, а
  подтверждение — сначала вызвать то же действие с тем же именем/MAC, потом очистить состояние.
  `AppState`/`Actions` в `types.slint` не меняются.
- `IconButton` крестика по контракту не входит в Tab-цепочку (`UI_KIT.md:177-181`); `Button`
  остаётся тем же компонентом, поэтому роль, метка, фокусное кольцо и `accessible-enabled` не
  меняются. Новых фокусируемых элементов в диалоге быть не должно.
- В `DialogFrame` нет focus trap и обработки Escape; не добавлять их этим PR — это было бы
  изменением поведения, а не дедупликацией.
- Остальные 8 диалогов (`AddDeviceDialog`, `SaveProfileDialog`, `ImportDialog`, `LayoutDialog`,
  `QuickTogglesDialog`, `CreatePresetDialog`, `PresetEditorDialog`, `LoadPresetDialog`) и inline-
  подтверждение перезаписи в `SaveProfileDialog:787-792,802`/`CreatePresetDialog:258-263,273` не трогать.

## 5. Рекомендуемый первый безопасный PR

**Объём (предложение):**

1. В `pages/add_device.slint` рядом с `DialogFrame` добавить `ConfirmDialog inherits DialogFrame`
   с небольшим API: `action-label`, `action-icon`, `action-kind` (по умолчанию `danger` или
   задаётся в экземпляре), `callback confirm()`, `callback cancel()`; внутри — та же нижняя
   строка `Cancel` + действие и `close => cancel()`. `DialogFrame` не переносить и не менять.
2. Переписать на него **только** три экспортируемых имени: `ConfirmForgetDialog`
   (`pages/add_device.slint`), `DeleteProfileDialog` (`pages/equalizer.slint`),
   `DeletePresetDialog` (`pages/presets.slint`). `app.slint` и импорты страниц при этом можно не
   менять: имена и сигнатуры наружу остаются прежними. `LoadPresetDialog` и формы не трогать.
3. Тексты (`@tr`), `dialog-width: 520px`, порядок кнопок, `kind: danger`, `has-icon`, `Icons.trash`,
   обработчики `AppState`/`Actions` и экспорт перенести без изменений. Новых строк перевода не
   добавлять; `@tr("Cancel")` уже есть в каталогах.
4. До написания кода проверить компилятором Slint, что в наследнике `DialogFrame` можно
   переназначить `close => { root.cancel(); }` (или что вызов базового колбэка из наследника
   допустим). Если нет — оставить `close` в каждом экземпляре, а общим сделать только нижний ряд;
   это всё равно меньше риска, чем менять `DialogFrame`.
5. Обновить `desktop/ui/UI_KIT.md` (строку компонентов и, при необходимости, описание
   подтверждений), если компонент становится частью контракта; `GUIDE.md`/`SOURCE.md` не меняются
   (это собственная разметка окна, не донорская). Это отдельный docs-хвост уже PR кода.

**Почему именно это первым:** у трёх диалогов совпадает не только вид, но и структура; общая
оболочка уменьшает дублирование без изменения страниц, токенов, `DialogFrame` и привязок.
`EmptyState` имеет больше видимых различий и меньше выгоды; `TwoColumns`/`Curve`/сетки либо не
общие, либо требуют существенно большего объёма проверок.

**Критерии приёмки будущего PR:**

- `git diff` — только упомянутые `.slint`-файлы, `UI_KIT.md` (если нужен) и evidence; `desktop/src/**`,
  `lib/**`, `types.slint`, `app.slint`, переводы и `DialogFrame` не менялись.
- Для трёх диалогов сохраняются: `title`/`description` на EN и RU (включая параметры и
  OS-вариант Forget), `Cancel`/действие/`Close` с прежними доступными именами, `520px`, порядок
  кнопок, `danger`+`trash`, очистка состояния и вызов действия.
- Headless-тест дерева доступности подтверждает роли/метки/порядок; UIA EN/RU подтверждает
  Cancel/Close и подтверждение на реальном окне; скриншоты — темы, размеры и масштабы.
- В PR указано, какие UIA-прогоны сделаны и какие нет; непройденное не выдаётся за проверенное.

## 6. Затронутые страницы, привязки и план проверок

### 6.1. Если выносится `ConfirmDialog` (рекомендуемый PR)

| Что                  | Где                                                                                                                                                                                                  |
| -------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Точки открытия       | `pages/devices.slint:36-44` (карточка → `confirm-forget-mac/name`), `pages/equalizer.slint:458-465` (меню профиля → `eq-deleting`), `pages/presets.slint:133-140` (меню пресета → `deleting-preset`) |
| Оверлеи в окне       | `app.slint:133-142` (`ConfirmForgetDialog`, `DeleteProfileDialog`, `DeletePresetDialog`); сам `app.slint` не меняется                                                                                |
| Состояние `AppState` | `confirm-forget-mac`, `confirm-forget-name` (`types.slint:522-523`), `eq-deleting` (`:425`), `deleting-preset` (`:446`)                                                                              |
| Действия `Actions`   | `forget(string)` (`types.slint:531`), `eq-delete(string)` (`:566`), `preset-delete(string)` (`:583`)                                                                                                 |
| Затрагиваемые экраны | My devices → подтверждение Forget; Equalizer → меню сохранённого профиля → Delete; Quick presets → меню карточки → Delete. Макет страниц и другие диалоги не меняются                                |
| Не затрагивается     | `desktop/src/**` Rust, `types.slint`, `app.slint`, `DialogFrame`, `Button`, `Icons`, переводы, `LoadPresetDialog`, формы SaveProfile/CreatePreset, `ImportDialog`, все остальные страницы            |

**Текущее покрытие (до PR):**

- Forget confirmation уже ведётся в `scripts/pilot-app-check.ps1:2545-2568`: открывается из карточки,
  проверяются заголовок/описание, Cancel оставляет запись, Forget удаляет её и освобождает сессию;
  снимок `forget-confirm`. Это единственный из трёх диалогов, который сценарий реально открывает.
- `DeleteProfileDialog`, `DeletePresetDialog`, `LoadPresetDialog` в UIA-сценарии не открываются:
  поиск по `scripts/pilot-app-check.ps1` не находит их заголовков/кнопок удаления. Их покрытие
  нужно добавить при PR, который их меняет.
- `Create preset` из пустого состояния (кнопка `EmptyPresets`) сценарий нажимает в `#341`-фазе
  (`:3243-3257`) и в библиотечной фазе (`:4163-4174`), но не проверяет иконку/тексты пустого
  состояния. `EmptyDevices` в пилотном UIA недостижим (всегда есть demo-запись); его покрывает
  headless-тест `accessibility.rs:1059-1092`.
- `wave4-acceptance.md` фиксирует на f5176bb10: пилот 828 проверок × 2 языка, release 155 × 2,
  PilotSettings 24 × 2; это ориентир объёма сценария, а не доказательство для будущего PR.

**Фокус и доступность (обязательно для будущего PR):**

- Headless: открыть каждый диалог через `AppState` (`set_confirm_forget_mac`/`set_eq_deleting`/
  `set_deleting_preset`), прочитать дерево: `Text` заголовка/описания, `Button` с метками
  `Cancel`, `Forget`/`Delete`, `Close`; порядок в дереве не изменился; ролей-регионов/лишних
  кнопок нет. `invoke_accessible_default_action()` на Cancel/Close очищает состояние и не вызывает
  действие; на действии — вызывает ровно один раз с прежним именем/MAC и очищает состояние.
  Удобный шов — `accessibility.rs` (там уже есть `invoke_accessible_default_action`).
- UIA: Tab в открытом диалоге доходит до `Cancel` и действия в прежнем порядке (крестик
  `IconButton` в Tab-цепочку не входит), Enter/Space срабатывают; проверить, что фокусное кольцо
  `Button` рисуется вокруг самой кнопки, а не группы/диалога. Не требовать Escape/focus trap —
  их сейчас нет.
- Доступные имена должны совпадать в EN и RU и с прежними: `Close`/`Закрыть`, `Cancel`/`Отменить`,
  `Forget`/`Забыть`, `Delete`/`Удалить`. Заголовок и описание читаются как текст.

**Локализация:**

- `cargo test --locked -p openscq30-desktop --test translations` (все 15 языков для статического
  `@tr`); в PR не должно появиться новых/осиротевших ключей.
- UIA EN и RU на каждый затронутый диалог (хотя бы Forget + Delete profile + Delete preset):
  параметризованные заголовки/имена, OS-вариант Forget, `Cancel` и действие. Русские строки —
  самые длинные для проверки переноса.

**Обе темы, минимальное окно, масштабы:**

- Обе темы (light/dark) на скриншотах диалогов: `danger`-кнопка (`Theme.error`), `Cancel`
  (обычная), фон `Theme.bg`, затемнение `Theme.scrim`. Цвета UIA не читает — нужны снимки.
- 1280×820 (предпочтительное) и 800×600 (минимум); 100/110/125 % контентной шкалы. На 800×600 и
  125 % длинный русский заголовок/описание должен остаться внутри карточки, а `Cancel` и действие
  — полностью видимыми и достижимыми (в подтверждениях нет своего `ScrollArea`; `DialogFrame`
  ограничивает карточку `min(dialog-width, width - 48px)` и `min(preferred-height, height - 60px)`).
  Проверять прямоугольники карточки, кнопок и окна; не ограничиваться скриншотом.
- Минимальная матрица: все три диалога функционально в EN и RU на 1280×820/100 % (light);
  каждый диалог на самом длинном RU-тексте — на 800×600 при 100/110/125 % в обеих темах; EN —
  хотя бы на 800×600/125 % для контроля переноса. Полный крест «3 диалога × 2 языка × 2 темы ×
  3 масштаба × 2 размера × 2 входа» не обязателен, но один диалог вместо трёх не годится:
  заголовки и описания разной длины. В отчёте перечислить, что именно проверено.

**Оба входа общего окна:**

- `AppWindow` один для `openscl4` и `openscl4 --desktop-pilot`; меняется общий диалог, поэтому
  нужны оба входа: пилот (`scripts/pilot-app-check.ps1 -Language en|ru`) и release
  (`-ReleaseWindow -Language en|ru`). Текущий release-сценарий проверяет Settings/сайдбар/
  фокус, но не эти диалоги; для него нужна отдельная фаза/проверка либо явная запись, что вход
  не покрыт UIA до добавления. Оба запуска — на одном бинарнике с записанным SHA.

**Команды будущего PR (не выполнялись в этом docs-only PR):**

```powershell
cargo fmt --all --check
cargo test --locked -p openscq30-desktop
cargo clippy --locked -p openscq30-desktop --all-targets -- -D warnings
cargo test --locked -p openscq30-desktop --test translations
pwsh scripts/pilot-app-check.ps1 -Language en -EvidenceSet 312 -ExePath <debug>/openscl4.exe
pwsh scripts/pilot-app-check.ps1 -Language ru -EvidenceSet 312 -ExePath <debug>/openscl4.exe
pwsh scripts/pilot-app-check.ps1 -Language en -EvidenceSet 312 -ReleaseWindow -ExePath <debug>/openscl4.exe
pwsh scripts/pilot-app-check.ps1 -Language ru -EvidenceSet 312 -ReleaseWindow -ExePath <debug>/openscl4.exe
```

Evidence перегенерируется на слитом дереве по `GUIDE.md` §6: `docs/evidence/<issue>-app-check-<lang>-{checks,uia}.txt`,
`docs/images/<issue>-*.png`, `docs/evidence/<issue>-gate-windows.txt`; старые снимки не
подтверждают новое изменение. Для docs-only PR UIA не нужен и не запускался.

### 6.2. Если позже выносится `EmptyState`

- Затронуты только `pages/devices.slint` и `pages/presets.slint` (плюс общий файл компонента и
  `UI_KIT.md`); `app.slint`, переводы и привязки — без изменений.
- Headless-тест `the_devices_page_without_cards_draws_the_empty_state` должен остаться зелёным;
  добавить аналогичную проверку для `EmptyPresets` (тексты, кнопка, отсутствие лишних регионов).
- UIA: пилот доходит до `EmptyPresets` в фазе `#341` и библиотечной фазе; после изменения
  проверять, что кнопка `Create preset` открывает диалог, а тексты на месте. `EmptyDevices` в
  пилотном UIA недостижим; для него — headless и/или отдельный release-вход с пустой конфигурацией.
- Скриншоты: 800×600 и 1280×820, 100/110/125 %, обе темы, EN/RU — иконка/заголовок/текст/кнопка
  не обрезаны, отступы как раньше.
- Не тянуть в компонент текстовые пустые подсказки и `ConnectionState`.

### 6.3. Если позже трогаются раскладки/сетки/кривые

- `responsive_layout.rs` (3 теста), `section_page_layout.rs` (4 теста), `overview_layout.rs`
  (`the_shortcut_grid_drops_a_column_when_the_content_scale_grows`,
  `the_quick_toggle_grid_takes_its_column_count_from_the_width_and_the_content_scale`),
  `accessibility.rs` (сетка устройств, пустое состояние, фокусные кольца), Rust-тесты кривых
  (`equalizer.rs:507-617`, `overview.rs:368+`) должны остаться зелёными.
- UIA: `#341`-фаза (`scripts/pilot-app-check.ps1:3070-3269`) гоняет Settings на 100/110/125 % × light/dark, а Equalizer, Quick presets и Comfort — только на 125 % в обеих темах (`:3088-3098`, `:3219-3268`); `#355`-фаза (`:3271+`) — минимальное окно Sound mode. Для кривых UIA не видит `Path`, поэтому нужны снимки и Rust-тесты геометрии.

## 7. Проверки этого PR

| Проверка                              | Результат                                                                                                                                                                         |
| ------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `git diff --name-only 20382600..HEAD` | только `docs/dedup-f4-ui.md`                                                                                                                                                      |
| Product/UI не тронуты                 | `desktop/**`, `lib/**`, `scripts/**`, переводы и эталоны отсутствуют в diff; `git status` чистый; UIA не запускался                                                               |
| Prettier                              | `prettier --check docs/dedup-f4-ui.md` — `All matched files use Prettier code style!` (Prettier 3.9.10); pre-commit hook также проверяет staged markdown                          |
| Метрики                               | `python scripts/dedup_metrics.py --over 1500` на базе: `desktop/ui` 24 файла / 8 551 строка, всего 104 081 product-строка, файлов > 1500 строк нет; после docs-only не изменились |
| Rust-гейт / clippy / cargo fmt        | Не запускались: product-код не менялся. Для будущего кодового PR — команды §6.1                                                                                                   |
| UIA                                   | Не запускалась: docs-only, экраны и привязки не тронуты. План — §6.1                                                                                                              |

Примечание: `docs/openscl4_dedup_plan.md` в этом worktree на базе отсутствует (он ведётся вне
ветки), поэтому ссылки плана на §5 (Ф4) использованы как постановка, а этот отчёт его не
редактирует.

## 8. Риски, ограничения и границы

- Выводы статические, на базе `20382600`; номера строк могут сдвинуться после других PR.
  Runtime-проверок и UIA у аудита нет намеренно.
- Главный риск рекомендуемого PR — не визуальный, а привязки: перепутанное действие или
  состояние при закрытии удалит/забудет не то. Его закрывают headless-тесты действий/очистки,
  UIA-проверки Cancel/Close/подтверждения и сохранение `AppState`/`Actions` без изменений.
- Второй риск — доступность/фокус: новый слой компонента не должен добавлять узлы, менять порядок
  кнопок или размеры фокусного кольца; проверять деревом и Tab-ом, а не только снимком.
- Тексты диалогов не должны стать общими «шаблонами с параметрами»: разные формулировки, OS-ветка
  Forget и подстановки имён — часть видимого поведения; их место — в экземплярах страниц.
- `ConfirmDialog` для `LoadPresetDialog` и `EmptyState` для двух пустых состояний — отдельные
  последующие решения; их нельзя «заодно» протащить в первый PR.
- `EqCurve` в `pilot.slint` и старый `gui/` не являются источниками компонентов этого окна;
  `docs/evidence/wave4-*` относится к своей ревизии и не является доказательством для нового PR.
- Аудит не меняет `desktop/ui/{UI_KIT,GUIDE,SOURCE}.md`, `docs/dedup-baseline.md`, план или
  parity-матрицу; при будущем кодовом PR обновляется только контракт UI-kit, если этого требует
  новый общий компонент.
