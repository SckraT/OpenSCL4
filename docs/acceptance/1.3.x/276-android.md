# Приёмка #276: закрытая Android-сборка 2.14.0 (новый мост)

Родительская волна: #261. Решения: [приёмка Android #143](https://github.com/SckraT/OpenSCL4/issues/143#issuecomment-7135073153),
[миграция #139](https://github.com/SckraT/OpenSCL4/issues/139#issuecomment-7134279052),
[ADR-0004](../../adr/0004-autoconnect-companion-presence.md).

## Итог

| Пункт                                                                       | Результат                                                             |
| --------------------------------------------------------------------------- | --------------------------------------------------------------------- |
| Подписанная release-сборка на тестируемой ревизии                           | да, все четыре ABI подписаны одним ключом                             |
| JVM/Rust-проверки                                                           | зелёные (53 Rust-теста, 445 JVM/Robolectric-тестов, 4 теста buildSrc) |
| Эмулятор: установка, Compose-пилот, разрешения, уведомления, виджет, плитка | проверено                                                             |
| Подписанное обновление с 1.0.2                                              | выполнено; данные и виджет сохранились                                |
| Контролируемый прогон на телефоне A3954                                     | **заблокирован**, телефон владельца недоступен                        |

Сборка принята для эмулятора, JVM-тестов, подписи и пути обновления. Пункт
приёмки про физический телефон (RFCOMM, LDAC, подтверждение записи после свежей
синхронизации, фоновое восстановление) остаётся открытым и не подменяется
эмулятором.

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
- конфигурация виджета: виджет, добавленный в 1.0.2, после подписанного
  обновления остался на домашнем экране и привязан к `SettingWidgetReceiver`
  (отдельный проход обновления с виджетом).

Подробности и ограничение доказательства данных (release-сборка не debuggable,
образ эмулятора production — приватные каталоги не читались; правила миграции
покрыты JVM/Robolectric) — в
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

## Эмулятор: что проверено

Окружение: AVD Pixel_8_Pro, образ `android-37.2;google_apis_playstore_ps16k;x86_64`,
Android 17 / API 37, ABI x86_64, signed x86_64 APK из bundle. Пилот этой ревизии
открывает виртуальный A3954 через UniFFI-мост (реальный транспорт появится после
#276), поэтому проверялись реальные Compose/сервис/уведомление/виджет/плитка
поверх виртуальной сессии.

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
- Виджет: `SettingWidgetReceiver` зарегистрирован, виджет добавлен через
  системный диалог; после публикации модульной ревизии домашний виджет показывает
  «A3954 / Firmware: 04.29 / Mode: Noise canceling / Equalizer: ...» (модель и
  прошивка, без адреса).
- Плитка: `LdacTileService` зарегистрирован и добавляется в список быстрых
  настроек (`cmd statusbar add-tile`, затем `settings get secure sysui_qs_tiles`
  содержит `custom(io.github.sckrat.openscl4/...LdacTileService)`), в том числе
  после обновления/reinstall.
- Отмена/завершение: «Close session» и действие «Disconnect» из уведомления
  закрывают сессию, снимают уведомление и обновляют Compose-экран; повторное
  открытие снова подключает виртуальную сессию.

Скриншоты: [пилот](../../evidence/1.3.x/276-android-emulator-pilot.png),
[результат цикла эквалайзера](../../evidence/1.3.x/276-android-emulator-eq-cycle-result.png),
[первый запуск: разрешение](../../evidence/1.3.x/276-android-fresh-install-permission.png),
[виджет после обновления](../../evidence/1.3.x/276-android-upgrade-widget.png).
Полный лог проверок — [276-android-emulator.txt](../../evidence/1.3.x/276-android-emulator.txt).

## Заблокировано: реальный телефон A3954

Не выполнено и не заменено эмулятором (нужен владелец с телефоном Liberty 4 Pro):
обрыв RFCOMM при сохранённой системной связи, переключение LDAC, подтверждённая
запись после свежей синхронизации, фоновое восстановление на реальном телефоне,
поведение виджета/плитки/уведомления на launcher вендора. Причина: у эмулятора
нет Bluetooth-собеседника (его Bluetooth HAL падает), а мост этой ревизии —
виртуальный. Подробно — [276-android-blocked.txt](../../evidence/1.3.x/276-android-blocked.txt).
После прогона на телефоне пункт закрывается отдельным отчётом/комментарием в #276.

## Ограничения и примечания

- Пилот этой ревизии без foreground-службы: Android может выгрузить процесс в фоне
  вместе с сессией; поведение «экран закрыт — сессия жива» проверено, длительный
  фон на телефоне — нет.
- Команда `cargo test` и Gradle-тесты выполнены на Windows-хосте локально;
  release-сборка и её подпись — CI. Android-instrumentation в CI не входит,
  запускалась только JVM/Robolectric-часть (по документации проекта).
- Паритет остальных моделей подтверждается существующими эталонными и
  виртуальными наборами (CI test-android / model parity), в объём этой приёмки не
  входит; отчёт фиксирует только сборку и её поверхности.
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
```

Обновление с 1.x: `gh release download v1.0.2`, установить
`openscl4-1.0.2-android-x86_64.apk`, затем `adb install -r` нового APK и
проверить «My devices»/«Quick Presets»/«My profiles» до и после.
