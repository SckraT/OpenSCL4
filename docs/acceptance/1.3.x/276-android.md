# Приёмка #276: закрытая Android-сборка 2.14.0 (новый мост)

Родительская волна: #261. Решения: [приёмка Android #143](https://github.com/SckraT/OpenSCL4/issues/143#issuecomment-7135073153),
[миграция #139](https://github.com/SckraT/OpenSCL4/issues/139#issuecomment-7134279052),
[ADR-0004](../../adr/0004-autoconnect-companion-presence.md).

## Итог

| Пункт                                                       | Результат                                                                                                                                                                                                           |
| ----------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Подписанная release-сборка на тестируемой ревизии           | да, все четыре ABI подписаны одним ключом                                                                                                                                                                           |
| JVM/Rust-проверки                                           | зелёные (53 Rust-теста, 445 JVM/Robolectric-тестов, 4 теста buildSrc)                                                                                                                                               |
| Эмулятор: установка, Compose-пилот, разрешения, уведомления | проверено                                                                                                                                                                                                           |
| Эмулятор: виджет и плитка                                   | виджет — регистрация, размещение и модульное состояние; плитка — регистрация и добавление в QS; клик по плитке через SystemUI не прогонялся                                                                         |
| Подписанное обновление с 1.0.2                              | выполнено; данные и размещённый виджет сохранились                                                                                                                                                                  |
| Паритет 40 моделей                                          | принят отдельно ([`docs/model-parity-1.2-acceptance.md`](../../model-parity-1.2-acceptance.md), #203); локально перепроверены матрица и session-наборы, физические модели не проверялись                            |
| Контролируемый прогон на телефоне A3954                     | **недостижим на этой ревизии**: модульный Android-транспорт виртуальный; нужен реальный транспорт (отдельное изменение — [#297](https://github.com/SckraT/OpenSCL4/issues/297)), после него #278 и прогон владельца |

Сборка принята по подписи, установке, эмулятору (виртуальный A3954), JVM/Robolectric
и подписанному обновлению с 1.0.2. Критерий про новый мост на реальном телефоне на
этой ревизии не выполняется и не может быть закрыт прогоном телефона на этом SHA:
модульный транспорт здесь виртуальный (см. «Заблокировано»).

## Артефакт

- Release run: [47933147472](https://github.com/SckraT/OpenSCL4/actions/runs/47933147472) — `success`.
- Ревизия: `cab31d94e910eae93be043ef60ad313bd12f5431`, working tree чистый.
- Версия: 2.14.0 (`versionCode` 2014000), application id `io.github.sckrat.openscl4`.
- Подпись: v2, сертификат `CN=OpenSCL4`, SHA-256
  `597f1984b9c99bec494195d71f9d24e131cace75c66b613698f05d6cdc32a14f` — одинаковый
  у всех ABI. `UNSIGNED_ANDROID=false`, шаг «Configure OpenSCL4 signing» успешен.
- `python scripts/release.py verify --preview` на bundle: `Verified OpenSCL4 2.14.0 at cab31d94...` (проверка lead).

| ABI         | APK                                       | SHA-256                                                            |
| ----------- | ----------------------------------------- | ------------------------------------------------------------------ |
| x86_64      | `openscl4-2.14.0-android-x86_64.apk`      | `768f2ff816703c446b96558bc2bc986d38ec121f13db1455839e76f286ad22ce` |
| x86         | `openscl4-2.14.0-android-x86.apk`         | `7d0c1fae307fcc54b07410062cc2e926bbdb2abf767c8f1db090f9773a68b3bc` |
| arm64-v8a   | `openscl4-2.14.0-android-arm64-v8a.apk`   | `34523f6782da39e2cbe6a1fed1c58f02614e26b0ffcb77537deefdc3c9dd4e18` |
| armeabi-v7a | `openscl4-2.14.0-android-armeabi-v7a.apk` | `cf225bd8cb56a5915268e28a613d4836b4bb9e8a0e80abb457228917f520fa79` |

`SHA256SUMS` в bundle совпадает с этими значениями. Подробный вывод
`apksigner verify --print-certs` и `build-android-*.json` — в
[276-android-release.txt](../../evidence/1.3.x/276-android-release.txt).

CI: [x86_64](https://github.com/SckraT/OpenSCL4/actions/runs/47933147472/job/147026754420) ·
[x86](https://github.com/SckraT/OpenSCL4/actions/runs/47933147472/job/147026754426) ·
[armeabi-v7a](https://github.com/SckraT/OpenSCL4/actions/runs/47933147472/job/147026754465) ·
[arm64-v8a](https://github.com/SckraT/OpenSCL4/actions/runs/47933147472/job/147026754611) ·
[bundle](https://github.com/SckraT/OpenSCL4/actions/runs/47933147472/job/147044539996).

## Обновление с 1.x: подпись и установка

1.0.2 (`openscl4-1.0.2-android-x86_64.apk`, sha256
`c8d05216338a1422bb1b82f8a2deee836d2067af25e323e14915a2da3aba5eff`) подписан тем же
сертификатом `597f1984...a14f`. Обновление `adb install -r` поверх 1.0.2 на
эмуляторе: `Success`; `versionCode` 1000002 → 2014000, `firstInstallTime`
сохранился. Ключ не подменялся — обновление с 1.x возможно.

После обновления без очистки данных:

- сохранённое демо-устройство Liberty 4 Pro осталось в «My devices»;
- быстрый пресет `acceptance-preset` и профиль эквалайзера `acceptance-eq` на месте;
- в logcat при первом старте 2.14.0 — `openscq30_lib::storage::migration: on migration version 1`;
- карточка пилота: «1.x profiles and quick presets were migrated»; пресет
  `acceptance-preset` виден в «Migrated quick presets» и применяется:
  «Migrated preset / Applied / Noise canceling»;
- виджет: отдельным проходом виджет, размещённый в 1.0.2, после подписанного
  обновления остался размещённым на домашнем экране и привязан к
  `SettingWidgetReceiver`. Сохраняется launcher-размещение (запись/ячейка в
  разметке и привязка launcher'а); provider uid и widget id при обновлении
  пакета меняются — это ожидаемое пересоздание хоста, а не перенос конфигурации.
  Настройки/слоты виджета на стороне приложения не читались (release-сборка не
  debuggable). Скриншот того прохода показывает legacy-состояние «Disconnected»
  (в тех данных 1.0.2 не было сохранённого устройства); активное модульное
  состояние виджета — отдельный снимок ниже.

Подробности и ограничение доказательства данных — в
[276-android-upgrade.txt](../../evidence/1.3.x/276-android-upgrade.txt).

## JVM и Rust

- `cargo test --locked -p openscq30-android` — 53 теста, 0 падений.
- `cargo clippy --locked -p openscq30-android --all-targets -- -D warnings` — успешно,
  `cargo fmt --all --check` — успешно.
- `.\gradlew.bat :buildSrc:test :app:testX86_64DebugUnitTest` — `BUILD SUCCESSFUL`,
  445 тестов приложения в 68 сьютах и 4 теста buildSrc, 0 падений; задача
  `:app:testX86_64DebugUnitTestRobolectric` выполнялась.
- Локальный JDK — JBR 25.0.3 (пин JDK 21 на этой машине не установлен; CI собирал
  релиз на Temurin 21.0.13.1). Это ограничение локального прогона, не сборки.

Подробности — в [276-android-jvm.txt](../../evidence/1.3.x/276-android-jvm.txt).

## Паритет 40 моделей

Паритет принят отдельно на ревизии `14ceb9a4...` (документ
[`docs/model-parity-1.2-acceptance.md`](../../model-parity-1.2-acceptance.md), тикеты
#203/#183, контракт #137): 40 из 40 публичных `DeviceModel` сопоставлены, 477
записей `coreCoverage`, 180 `confirmedState`, нет `parityPending`. В этой приёмке
на `cab31d94` локально перепроверены матрица и session-наборы:

- `python -m unittest scripts.tests.test_model_parity scripts.tests.test_parity_vocabulary` — 15 тестов, OK;
- `cargo test --locked -p openscl4-models -p openscl4-session -p openscl4-transport-mock` — 1358 тестов, 0 падений (включая `a3954_parity`, `a3949_parity`, `a3062_parity`, family/replay-наборы).

Это виртуальные/эталонные проверки; физические модели в этой приёмке не
проверялись. Подробно — [276-android-parity.txt](../../evidence/1.3.x/276-android-parity.txt).

## Эмулятор: что проверено

Окружение: AVD Pixel_8_Pro, образ `android-37.2;google_apis_playstore_ps16k;x86_64`,
Android 17 / API 37, ABI x86_64, signed x86_64 APK из bundle. На этой ревизии
`ModularSessionService::open()` открывает `VirtualSoundcoreDevice`
(`android/src/modular/service.rs`), а `docs/android-interface.md:166` фиксирует
«The modular transport remains virtual until #276»; реальный Android-транспорт —
отдельное изменение [#297](https://github.com/SckraT/OpenSCL4/issues/297), после
него #278 — этап интеграции (включение модульного ядра по умолчанию). Поэтому
проверялись реальные Compose/сервис/уведомление/виджет/плитка
поверх виртуальной сессии, а не физический Bluetooth.

- Первый запуск: экран «Bluetooth Permission is Required» → системный диалог →
  `BLUETOOTH_CONNECT` выдан; `POST_NOTIFICATIONS` сам по себе не запрашивается.
- ADR-0004: без разрешения на уведомления тумблер «Auto Connect» не включается и
  объясняет причину тостом; после выдачи разрешения включается foreground-служба
  `AutoConnectService` с уведомлением «Waiting for a device» на канале
  `AutoConnectChannel`; выключение останавливает службу и убирает уведомление.
  Отзыв разрешения и перезапуск приложения выключают автоподключение с
  объяснением (лог `AutoConnectStart: turning auto connect off ...`).
- Пилот (`Settings → Modular session pilot`): Connected, подтверждённое состояние
  (модель A3954, прошивка 04.29 — эталон виртуальной сессии, батареи), смена
  режима и эквалайзера с типизированными результатами «Changed/Applied/Restored»,
  LDAC On→Off→On, захват и применение быстрого пресета, применение
  мигрированного 1.x-пресета.
- Уведомление: id=1, канал `com.oppzippy.openscq30.notification.DeviceServiceChannel`,
  заголовок «Connected to A3954», текст «Mode: Noise canceling / LDAC: On»,
  действие «Disconnect», не ongoing; адресов и серийников в поверхностях нет.
  Пока работала legacy-служба демо-устройства, она владела тем же id/каналом, а
  модульные поверхности были подавлены; после явного отключения legacy-службы
  модульное уведомление заняло тот же канал/id.
- Виджет: `SettingWidgetReceiver` зарегистрирован; виджет добавлен через
  системный диалог. Проверено: привязка размещённого экземпляра к launcher-хосту
  и приход модульного состояния — после публикации ревизии виджет показывает
  «A3954 / Firmware: 04.29 / Mode: Noise canceling / Equalizer: ...» (модель и
  прошивка, без адреса). Не проверялось: действия виджета на launcher вендора и
  приватные настройки виджета (release-сборка не debuggable).
- Плитка: `LdacTileService` зарегистрирован и принимается системой как
  QS-компонент (`cmd statusbar add-tile`, затем `settings get secure sysui_qs_tiles`
  содержит `custom(io.github.sckrat.openscl4/...LdacTileService)`), в том числе
  после обновления/reinstall. Клик по плитке через панель SystemUI не прогонялся;
  проекция состояния плитки покрыта JVM-тестами.
- Отмена/завершение: «Close session» и действие «Disconnect» из уведомления
  закрывают сессию, снимают уведомление и обновляют Compose-экран; повторное
  открытие снова подключает виртуальную сессию. Смена устройства между двумя
  модульными устройствами на эмуляторе недостижима (в этой ревизии одна
  виртуальная сессия A3954); порядок/смена покрыты JVM-тестами
  (`ModularPilotDeviceSwitchTest` и coordinating-наборы).

Скриншоты: [пилот](../../evidence/1.3.x/276-android-emulator-pilot.png),
[результат цикла эквалайзера](../../evidence/1.3.x/276-android-emulator-eq-cycle-result.png),
[активный модульный виджет](../../evidence/1.3.x/276-android-emulator-widget-modular.png),
[первый запуск: разрешение](../../evidence/1.3.x/276-android-fresh-install-permission.png),
[размещённый виджет после обновления](../../evidence/1.3.x/276-android-upgrade-widget.png).
Полный лог проверок — [276-android-emulator.txt](../../evidence/1.3.x/276-android-emulator.txt).

## Заблокировано: критерий 2 (новый мост на реальном телефоне)

На этой ревизии (`cab31d94`) модульный Android-мост не имеет реального
транспорта: `android/src/modular/service.rs` импортирует
`openscl4_transport_mock::VirtualSoundcoreDevice` (строка 31) и
`open()` вызывает `self.open_with(VirtualSoundcoreDevice, virtual_a3954_target())`
(строки 271–273); `docs/android-interface.md:166` прямо говорит, что модульный
транспорт остаётся виртуальным до #276. Поэтому прогон телефона на этом SHA
проверил бы legacy-путь, а не новый мост, и **не мог бы закрыть** критерий про
обрыв RFCOMM при сохранённой системной связи, LDAC, подтверждённую запись после
свежей синхронизации и фоновое восстановление.

Чтобы критерий стал достижим, нужны: (1) реальный Android-транспорт в модульном
мосте — отдельное изменение [#297](https://github.com/SckraT/OpenSCL4/issues/297)
(«Android: реальный RFCOMM-транспорт для модульного моста»), не входящее в эту
приёмку; (2) после него #278 (включение модульного ядра по умолчанию в закрытой
сборке 1.3.x) — этап интеграции, а не сам транспорт; (3) затем прогон владельца в
#276 на A3954 с наушниками. Пункт #276 остаётся открытым; отчёт не утверждает,
что телефонный прогон этого SHA его закрывает.

Подробно — [276-android-blocked.txt](../../evidence/1.3.x/276-android-blocked.txt).

## Ограничения и примечания

- Пилот этой ревизии без foreground-службы: Android может выгрузить процесс в фоне
  вместе с сессией; поведение «экран закрыт — сессия жива» проверено, длительный
  фон на телефоне — нет.
- `cargo test` и Gradle-тесты выполнены на Windows-хосте локально;
  release-сборка и её подпись — CI. Android-instrumentation в CI не входит,
  запускалась только JVM/Robolectric-часть (по документации проекта).
- Эмулятор: adb root недоступен (production-образ), release-сборка не debuggable —
  приватные каталоги приложения не читались; данные подтверждены UI и
  JVM/Robolectric-тестами миграции. Bluetooth HAL эмулятора падает (SIGABRT в
  `android.hardware`) — физический Bluetooth не проверялся.
- В отчёте и логах нет MAC-адресов, серийников и других идентификаторов; модель и
  прошивка виртуального A3954 приведены как эталон сессии.

## Воспроизведение

```powershell
gh run download 47933147472 -n release-android-x86_64 -D artifacts\x86_64
adb install artifacts\x86_64\openscl4-2.14.0-android-x86_64.apk
adb shell cmd package resolve-activity --brief io.github.sckrat.openscl4
# -> io.github.sckrat.openscl4/com.oppzippy.openscq30.MainActivity

# проверка подписи
$env:ANDROID_HOME = "$env:LOCALAPPDATA\Android\Sdk"
& "$env:ANDROID_HOME\build-tools\37.0.0\apksigner.bat" verify --print-certs `
  artifacts\x86_64\openscl4-2.14.0-android-x86_64.apk

# паритет на локальной ревизии
python -m unittest scripts.tests.test_model_parity scripts.tests.test_parity_vocabulary -v
cargo test --locked -p openscl4-models -p openscl4-session -p openscl4-transport-mock
```

Обновление с 1.x: `gh release download v1.0.2`, установить
`openscl4-1.0.2-android-x86_64.apk`, затем `adb install -r` нового APK и
проверить «My devices»/«Quick Presets»/«My profiles» до и после.
