# Паритет wave 1: информация устройства из подтверждённого состояния

Имена и шаблоны путей к снимкам в этом отчёте относятся к [архиву UIA](evidence/screenshots.md).

**Фаза:** 0.2 плана дедупликации ([#312](https://github.com/SckraT/OpenSCL4/issues/312), план §2);
задача дедупликации product-строк [#372](https://github.com/SckraT/OpenSCL4/issues/372).
**База:** `origin/master` `3bbed55559964a8f721ef46996b1cf69425baf58` (merge batch 7, PR #371).
**Ветка:** `codex/parity-wave1`, worktree `D:\OpenSCL4-wt\parity-wave1`,
`CARGO_TARGET_DIR=D:\OpenSCL4-target\parity-wave1\cargo`.
**Дата прогона:** 2026-12-13.

Это первый **продуктовый** PR паритета: batch 1–7 заполняли матрицу только существующими
`test:`-доказательствами и не меняли продукт, wave 1 закрывает часть строк, для которых
возможности не было ни в каталоге, ни в пилоте. Взяты информационные возможности, которые
легаси-окно уже показывало, а модульные поверхности не публиковали: `isCharging`,
`isChargingLeft`, `isChargingRight`, `hostDevice` и `twsStatus` на пилоте.

## 1. Задача и границы

1. `isCharging` — декодировать байт заряда одиночной батареи из подтверждённого состояния
   девяти моделей; `isChargingLeft`/`isChargingRight` — два байта заряда из четырёхбайтового
   легаси-блока `DualBattery` двадцати четырёх моделей. Опубликовать строки в общем каталоге
   (`lib/src/client/catalog.rs`) и в пилоте (информационные строки страницы About); CLI
   `device` обязан их отдавать.
2. `hostDevice` — опубликовать ведущий наушник для 22 моделей, у которых значение уже есть в
   подтверждённом состоянии (`tws_status.host`, `paired.tws.host`, separate-identity), и
   показать строку в пилоте. Пять моделей (A3031, A3949, D1202, D1202C, D1301) уже читали
   его в CLI и сохраняют прежнее доказательство.
3. `twsStatus` — информационная строка пилота из общего компонента, без страничной копии.
4. Обновить `docs/model-parity-surfaces.json` только там, где новые тесты действительно
   покрывают модель и поверхность; остальное оставить `unknown`/`missing`. Исключений не
   заводить; кнопки A3931/A3935 и `autoPowerOff` A3028/A3029 не трогать (отдельное решение).

## 2. Методика

1. **Ядро — доказательство декодирования.** Байты заряда и ведущего наушника взяты из
   легаси-парсеров (`lib/src/devices/soundcore/common/structures/battery.rs`,
   `.../tws_status.rs`) и из уже закоммиченных состояний `core/data/*`: одиночные модели читают
   байт заряда сразу за уровнем (`SingleBattery`: уровень, заряд), парные — четыре байта
   `DualBattery` сразу за TWS-статусом (уровень левый, уровень правый, заряд левый, заряд
   правый), ведущий наушник — первый байт TWS-статуса. Значение байта заряда трактуется как в
   легаси-парсере `IsBatteryCharging`: `1` — заряжается, любое другое — не заряжается; для
   ведущего наушника байт вне `0`/`1` остаётся неизвестным, а не выбирает сторону.
2. **Состояние ядра.** `DeviceState` получил два поля `battery_charging_left` и
   `battery_charging_right` рядом с существующим `battery_charging`; `host_device` уже был, но
   заполнялся только у A3031, A3949, D1202, D1202C и D1301. Модели заполняются по тем же
   байтам, что и раньше: отдельных кадров и запросов не добавлено, запись не появилась —
   возможности остаются read-only, как в легаси-окне.
3. **Каталог.** `SettingId::IsChargingLeft`/`IsChargingRight` добавлены в информационные
   настройки; значения заряда и TWS/ведущего наушника теперь отдаются с переводом
   (`fl!("charging")`, `fl!("not-charging")`, `fl!("connected")`, `fl!("disconnected")`,
   `fl!("left")`, `fl!("right")`), поэтому пилоту не нужен второй источник перевода.
4. **Пилот.** Страница About (`desktop/src/pilot/app_settings.rs`) собирает информационные
   строки из общего каталога: прошивка, затем строки заряда, TWS-статуса и ведущего наушника
   ровно у тех моделей, у которых подтверждённое состояние эти поля несёт. Строки — общие
   компоненты `SettingsPanel`/`Info`, новые страничные копии не заводились. Локализация:
   `Is Charging (Left)`/`Is Charging (Right)` добавлены в `desktop/ui/components/localized.slint`
   и русский каталог `desktop/translations/ru/...po`.
5. **Тесты.** Ядро: `core/crates/models/tests/wave1_information_decode.rs` (существующие
   фикстуры `core/data/*`, эталонные тела A3028/A3029, A3931/A3935, A3933/A3939 — в их
   семейных тестах). CLI: `cli/tests/wave1_information.rs` — каждый код открывает собственный
   виртуальный responder и читает `isCharging*`/`hostDevice` через `device list-settings` и
   `device setting --get`. Пилот: тест
   `the_wave_one_families_publish_the_measured_information_rows` в
   `desktop/src/pilot/app_wiring.rs` собирает строки About для каждого кода из его же
   подтверждённого состояния; живой путь через `AppWindow` проверяет существующий тест
   страницы About.
6. **CLI pilot JSON.** Снимок `openscl4 pilot` для одиночных моделей уже публиковал
   `battery.charging` у A3116; теперь его несут и остальные восемь моделей с измеренным байтом
   заряда (A3004, A3005, A3027, A3028, A3029, A3030, A3033, A3062), поэтому их
   characterization-снимки в `cli/tests/pilot_*` обновлены тем же изменением. Каталог
   (`device list-settings`/`setting`) — основной контракт CLI; снимок `pilot` остаётся его
   дополнением.
7. **Честность.** Доказательства не переносятся между моделями: пилот-тест называет
   собственные значения каждого responder'а, CLI-тест — собственный responder каждой модели.
   Модели, чья легаси-регистрация не монтирует `tws_status` (A3909) или не несёт capability в
   матрице (A3944), остаются без строки `hostDevice`, как и в легаси-окне.

## 3. Что закрыто

Все закрытые клетки — `verified` с `test:`-доказательством на модульной поверхности; ничего
не переведено в `exception`, `missing` не менялись.

| Возможность              | Модели | Поверхности | Клеток | Доказательство                                                                          |
| ------------------------ | -----: | ----------- | -----: | --------------------------------------------------------------------------------------- |
| `isCharging`             |      9 | pilot, cli  |     17 | CLI: `the_single_battery_families_report_the_measured_charging_flag`; пилот: пилот-тест |
| `isChargingLeft`/`Right` |     24 | pilot, cli  |     96 | CLI: `the_dual_battery_families_report_the_measured_per_side_charging_flags`            |
| `hostDevice`             |     22 | cli         |     22 | CLI: `the_tws_status_families_report_the_measured_host_device`                          |
| `hostDevice`             |     27 | pilot       |     27 | пилот: `the_wave_one_families_publish_the_measured_information_rows`                    |
| `twsStatus`              |     27 | pilot       |     27 | тот же пилот-тест                                                                       |

Итого **189 клеток** (78 CLI + 111 пилота). У A3116 `isCharging` в CLI был `verified`
раньше — его клетка не менялась, поэтому в таблице 17, а не 18 клеток `isCharging`.

Модели: одиночная батарея — A3004, A3005, A3027, A3028, A3029, A3030, A3033, A3062, A3116;
парная — A3031, A3909, A3926, A3930, A3931, A3933, A3935, A3936, A3939, A3944, A3945, A3947,
A3948, A3949, A3951, A3952, A3953, A3954, A3955, A3957, A3959, A3968, D1202, D1202C;
`hostDevice`/`twsStatus` — те же парные, кроме A3909 и A3944, плюс A3330, A3388, A3876,
D1101 и D1301.

### 3.1 Значения из фикстур

Заряд (левый/правый) и ведущий наушник, которые проверяют тесты:

| Модели                                                        | Заряд L/R                              | Ведущий                                       |
| ------------------------------------------------------------- | -------------------------------------- | --------------------------------------------- |
| A3004, A3005, A3027, A3028, A3029, A3030, A3033, A3062, A3116 | нет (одиночная батарея, заряд `false`) | —                                             |
| A3031                                                         | `false`/`true`                         | Left                                          |
| A3909                                                         | `false`/`false`                        | —                                             |
| A3926                                                         | `false`/`true`                         | Left                                          |
| A3930                                                         | `false`/`false`                        | Right                                         |
| A3931, A3933, A3935, A3939                                    | `false`/`false`                        | Left                                          |
| A3936                                                         | `true`/`true`                          | Right                                         |
| A3944                                                         | `false`/`false`                        | —                                             |
| A3945, A3947, A3948, A3949                                    | `false`/`false`                        | Left/Right/Left/Right                         |
| A3951                                                         | `true`/`false`                         | Left                                          |
| A3952, A3953, A3954, A3957, A3959, A3968, D1202, D1202C       | `false`/`false`                        | Right/Right/Right/Left/Right/Left/Right/Right |
| A3955                                                         | `false`/`true`                         | Left                                          |
| A3330, A3388, A3876, D1101, D1301                             | нет (нет capability)                   | Right/Left/Right/Left/Right                   |

A3959 — случай, где легаси-парсер читает `255` в байтах заряда как «не заряжается»; модульное
состояние повторяет это измеренное правило, а не выдаёт байт за неизвестный.

## 4. Что осталось и почему

- **`hostDevice` у A3909 и A3944.** Матрица не перечисляет `hostDevice` для этих кодов: их
  легаси-регистрация не монтирует модуль `tws_status` (A3909: `a3909_equalizer`,
  `button_configuration`, `dual_battery`, serial/firmware; A3944 — то же без TWS-модуля).
  Состояние содержит TWS-байты, но продукт их не показывал, поэтому каталог и пилот строку не
  заводят: capability не входит в матрицу, паритетная клетка не создаётся.
- **`twsStatus` у A3909/A3944.** Матрица не перечисляет эту capability для этих кодов, хотя
  подтверждённое состояние несёт `tws_connected`, а каталог CLI уже давно отдаёт по нему
  строку `twsStatus`; пилот wave 1 показывает её на About для тех же моделей, потому что
  информационные строки строятся из общего каталога. Это существующее расхождение
  «поверхность шире матрицы»: клеток в матрице нет, `+189` эти строки не меняют, и wave 1 их
  не сертифицирует. Заводить для них capability — отдельное изменение входной матрицы
  `model-parity-1.2.json`, а не эта волна.
- **Одиночные модели** не получают `isChargingLeft`/`isChargingRight`: у них одна батарея и
  легаси-модуль `single_battery` регистрирует только `isCharging`.
- **Запись не добавлялась.** Все три возможности — read-only информация в легаси-окне; сессия
  не получает новых команд, поэтому корректность записи не заявляется и не проверяется.
- **Оставшиеся `unknown`/`missing`** на этих моделях — прежние продуктовые гэпы (суб-настройки
  Sound modes на пилоте, `presetEqualizerProfile` без core-таблицы, `autoPowerOff`
  A3028/A3029, кнопки A3931/A3935 и т.д.); wave 1 их не трогает.

## 5. Готовность гейта до и после

| Метрика                             | До (база `3bbed5555`) |             После wave 1 |         Δ |
| ----------------------------------- | --------------------: | -----------------------: | --------: |
| `verified`                          |                  2844 |                     3033 |      +189 |
| `exception`                         |                   126 |                      126 |         0 |
| `missing`                           |                   113 |                      113 |         0 |
| `unknown`                           |                   320 |                      131 |      −189 |
| Готовность (`verified`+`exception`) |  2970 / 3403 = 87,3 % | 3159 / 3403 = **92,8 %** | +5,5 п.п. |

По поверхностям:

| Поверхность     | До (verified / unknown) | После (verified / unknown) |
| --------------- | ----------------------: | -------------------------: |
| `desktop-pilot` |               815 / 197 |                   926 / 86 |
| `cli`           |               895 / 123 |                   973 / 45 |

`--check` остаётся **красным**: 244 блокирующие строки вместо 433. Это ожидаемо — гейт
закрывают остальные волны продукта, а не один PR.

## 6. Проверки

```sh
python -m unittest discover -s scripts/tests -v
python scripts/model_parity_surfaces.py --report
python scripts/model_parity_surfaces.py --check   # намеренно красный: 244 строки
prettier --check docs/*.md
cargo fmt --all --check
cargo test --locked -p openscl4-models --test wave1_information_decode
cargo test --locked -p openscl4-models -p openscl4-session
cargo test --locked -p openscq30-cli --test wave1_information
cargo test --locked -p openscq30-cli --test device
cargo test --locked -p openscq30-lib -p openscq30-desktop
cargo clippy --locked -p openscq30-lib -p openscq30-desktop -p openscq30-cli --all-targets -- -D warnings
cargo build --locked -p openscq30-desktop --bin openscl4
pwsh scripts/pilot-app-check.ps1 -Language en -EvidenceSet parity-wave1 -ExePath <debug>/openscl4.exe
pwsh scripts/pilot-app-check.ps1 -Language ru -EvidenceSet parity-wave1 -ExePath <debug>/openscl4.exe
```

Результаты прогона на этой ветке:

| Команда                                                                                                             | Результат                                                                         |
| ------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------- |
| `python -m unittest discover -s scripts/tests -v`                                                                   | OK, 111 тестов                                                                    |
| `python scripts/model_parity_surfaces.py --report`                                                                  | 3033 `verified`, 126 `exception`, 113 `missing`, 131 `unknown`; готовность 92,8 % |
| `python scripts/model_parity_surfaces.py --check`                                                                   | exit 1 — 244 блокирующие строки, это ожидаемо                                     |
| `prettier --check docs/model-parity-wave1.md docs/dedup-parity-gate.md docs/development.md desktop/ui/UI_KIT.md`    | OK                                                                                |
| `cargo fmt --all --check`                                                                                           | OK                                                                                |
| `cargo test --locked -p openscl4-models -p openscl4-session -p openscq30-lib -p openscq30-desktop -p openscq30-cli` | 2506 passed, 0 failed (94 test-бинарника)                                         |
| `cargo clippy --locked -p openscq30-lib -p openscq30-desktop -p openscq30-cli --all-targets -- -D warnings`         | OK, предупреждений нет                                                            |
| `cargo build --locked -p openscq30-desktop --bin openscl4`                                                          | OK                                                                                |
| `pwsh scripts/pilot-app-check.ps1 -Language en -EvidenceSet parity-wave1 -ExePath <debug>/openscl4.exe`             | 830 checks, 0 FAIL; EN About-строки `#372` — PASS                                 |
| `pwsh scripts/pilot-app-check.ps1 -Language ru -EvidenceSet parity-wave1 -ExePath <debug>/openscl4.exe`             | 830 checks, 0 FAIL; RU About-строки `#372` — PASS                                 |

UIA-прогоны — это committed-логи `docs/evidence/parity-wave1-app-check-{en,ru}-{checks,uia}.txt`
и скриншоты `docs/images/parity-wave1-about-{en,ru}.png` (их же имена печатает сам UIA-лог:
`saved parity-wave1-*.png`). Набор назван `parity-wave1`, а не `wave1`: имена
`docs/evidence/wave1-*` и `docs/images/wave1-about-*.png` уже заняты приёмкой
кросс-платформенной волны 1 (коммит `2567a97d7`), и wave 1 паритета их не перезаписывает.
Прогон — обычный сценарий пилота: страницы About с новыми информационными строками
(`Is Charging (Left)`/`Is Charging (Right)`, TWS status, Host Device; русские подписи —
`Заряжается (левый)`/`Заряжается (правый)`, `Состояние соединения TWS`, `Ведущий наушник`)
проверены в EN и RU на виртуальном Liberty 4 Pro (`A3954`), по 830 проверок на язык. Каждая
информационная проверка сверяет строку целиком — подпись и её значение идут в UIA-дереве
подряд (`Text name='Is Charging (Left)'` → `Text name='Not Charging'`), поэтому слово
`Connected` из боковой панели не может закрыть проверку TWS-статуса; дерево About-страницы
записано в UIA-лог. Оба прогона завершились exit 0, MAC/адресов и локальных путей в логах
нет.

## 7. Ссылки

- [Гейт паритета](dedup-parity-gate.md) · [Матрица `model-parity-surfaces.json`](model-parity-surfaces.json)
- [Исключения](model-parity-exceptions.md) · [Входная матрица](model-parity-1.2.json)
- [Заполнение batch 7](model-parity-fill-batch7.md) — предыдущий PR гейта.
- UIA-прогоны: [EN checks](evidence/parity-wave1-app-check-en-checks.txt) ·
  [EN UIA](evidence/parity-wave1-app-check-en-uia.txt) ·
  [RU checks](evidence/parity-wave1-app-check-ru-checks.txt) ·
  [RU UIA](evidence/parity-wave1-app-check-ru-uia.txt) ·
  [About EN](https://github.com/SckraT/OpenSCL4/blob/c21232befddb64b595785837c6a867d760cdddca/docs/images/parity-wave1-about-en.png) · [About RU](https://github.com/SckraT/OpenSCL4/blob/c21232befddb64b595785837c6a867d760cdddca/docs/images/parity-wave1-about-ru.png)
