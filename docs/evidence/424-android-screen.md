# #424 — штатный экран устройства в закрытом режиме: отчёт самопроверки

Тикет: [#424](https://github.com/SckraT/OpenSCL4/issues/424), часть
[#420](https://github.com/SckraT/OpenSCL4/issues/420), волна
[#261](https://github.com/SckraT/OpenSCL4/issues/261).

- Worktree: `D:\OpenSCL4-wt\android-424-screen`, ветка `codex/android-424-screen`.
- База: `e86f82dd2d317f137e6e62f6c0a459884db1acb8` (`integration/android-424-base`,
  объединение #421+#297+#422+#423). Целевая ветка PR — `integration/android-424-base`;
  обычный релизный путь и `master` не менялись.
- Новых Activity, навигационных destination или второго клиента нет: закрытый режим использует
  существующий `DeviceSettingsScreen`-маршрут и его `SoundOverview`, карточку и редакторы.

## Исправления после первого независимого ревью (#455)

- **P1, старый снимок под новой целью.** `ModularPilotState.targetKey` — непрозрачный номер кампании
  координатора; он публикуется в одном объекте с view/token/sequence и увеличивается в `beginCampaign`
  и `failSelection`. Гейт `OpenSCQ30RootViewModel` требует и новый `targetKey`, и новую sequence.
  Регрессия: `aNewSequenceFromTheOldSessionAfterTheTargetChangeIsNotShownForTheNewDevice` подаёт
  снимок A с новой sequence и тем же token уже после target B и проверяет, что экран пуст до
  кампании B (новый ключ); `AutoConnectCoordinatorTargetTest` проверяет рост ключа при переключении
  и отказе выбора.
- **P2, разблокировка посреди batch.** `ModularSettingsWriter` выставляет pending-маркеры для всех
  значений batch сразу, держит их до окончательного завершения и отклоняет повторный `submit` на
  всё время batch, включая `awaitFreshState`. Регрессия
  `aBatchKeepsPendingAcrossTheFreshStateWaitAndRejectsAConcurrentSubmit`: после первого `Applied`
  до свежей ревизии pending не пуст, конкурентная запись не вызывает `writeSetting`, затем второй шаг
  получает свежую ревизию.
- **P2, Forget после пересоздания Activity.** `onDeviceUnpaired` теперь также проверяет адрес
  `modularScreenState` и активную цель service-соединения, а не только локальный выбор/legacy-статус.
  Регрессия `forgettingTheAdoptedModularTargetWithoutASelectionStopsTheService` показывает активную
  модульную цель без локального выбора, вызывает Forget и проверяет broadcast Disconnect/stop.
- **P2, lifecycle/фон.** В `ModularDeviceScreenLifecycleTest` добавлены реальный поворот
  landscape→portrait, фоновое подтверждённое изменение режима при Activity в `CREATED` с проверкой
  его появления после `RESUMED`, и проверка счётчика регистраций слушателя `subscriptionCount`:
  после одного подключения регистрация ровно одна и не растёт при повторе/повороте/фоне/возврате.
- **P3, `equalizerImportExport`.** `toDeviceSettingsContent()` больше не копирует локальные действия
  в плоский список `settings`; A3949-тест содержит это действие, проверяет отсутствие в обоих
  списках и независимый литеральный ожидаемый список остальных строк.
- **P3, дрейф фикстур.** JVM-фикстура A3062 исправлена на реальные `Custom/Adaptive`, значения
  `Adaptive`/`Normal`/5 и реальные строки; KDoc/документация явно ограничивают Compose-выводы:
  A3062/A3949 — ручные снимки по форме проверенных `open_with` строк, а полные набор, значения и
  доступность доказываются только Rust `catalog_tests`/`open_with`.

## Что подключено

- `DeviceServiceConnection` зеркалирует поток службы `DeviceService.modularPilotState` и
  внутрипроцессный адрес выбранной цели (`DeviceService.modularTargetAddress`, только для
  сопоставления состояния и навигации, не для экрана и логов). `OpenSCQ30RootViewModel` показывает
  состояние только при совпадении цели с выбором, а также когда опубликованные координатором
  непрозрачный `targetKey` и последовательность новее зафиксированных при выборе. `targetKey`
  публикуется атомарно с состоянием и растёт при старте кампании или отказе выбора, поэтому новая
  ревизия старой сессии, пришедшая уже после смены адреса службы, но до обработки выбора
  координатором, сохраняет старый ключ и не показывается. Старый снимок скрывается при переключении,
  а после пересоздания Activity совпадающая сессия службы переиспользуется без нового `openSession`.
  При забвении активной записи после такого пересоздания (когда локального выбора в новой ViewModel
  уже нет) сессия всё равно останавливается по адресу принятой цели/экрана.
- `ModularDeviceSettingsScreen` сохраняет существующие overview/страницы: карточка показывает
  заряд из строк `batteryLevel*` каталога и прошивку из подтверждённого снимка; строки, типы,
  диапазоны, варианты и доступность берутся из `ModularSnapshot.catalog`. Нет таблицы моделей в
  Kotlin. Локальные действия импорта/экспорта профилей эквалайзера скрыты до #426; вкладка быстрых
  пресетов и настройки уведомлений не показываются до #426/#430; страница эквалайзера использует
  общие каталожные редакторы до #425. Это ограничения объёма #424, а не выдуманные возможности.
- `ModularSettingsWriter` отправляет `ModularDeviceService.writeSetting` с токеном сессии и
  ревизией показанного снимка. Пока ответа нет, строка показывает запрошенное значение только как
  отключённый маркер ожидания, а экран — баннер «Applying…». Результат — типизированный
  `ModularPilotWriteOutcome`: `Applied` (подтверждено свежим состоянием), `AlreadyInState`,
  `Accepted` (подтверждение приёма, но не значения), `Rejected(reason)` до кадра, `Failed`
  (включая `Unconfirmed`/`ConfirmationInterrupted`/`Disconnected`) и sleep-audio partial/mismatch.
  Подтверждённые строки обновляются только из следующей ревизии потока службы, не из запрошенного
  значения и не из снимка результата. Второй шаг позиционной шкалы ждёт свежую ревизию. Весь batch
  держит pending-маркеры и отклоняет конкурентный `submit`, пока не завершён его последний шаг,
  включая ожидание свежей ревизии между первым и вторым шагом.
- При `Reconnecting` и `Failed` последний подтверждённый снимок остаётся на экране, элементы
  только для чтения, показана типизированная причина; после окна восстановления Retry вызывает тот
  же `AutoConnectCoordinator`. Свежий `Ready` снова открывает запись. Смена выбора/сессии очищает
  ожидание и результат; поздний результат прежней сессии отбрасывается.
- Для темы, крупного шрифта и TalkBack используются существующие Material-компоненты и
  локализованные строки. Новые строки переведены на русский; добавлены RU-строки статусов,
  ошибок, результатов записи и отказов, используемых экраном. Баннеры ожидания/результата —
  вежливые live-region; плитки режимов — доступные radio-кнопки с выбранным состоянием, при
  недоступности они отключены. Адрес, серийник и имя источника на экран не попадают.

## Доказательства по критериям

### A3954: обратимый цикл NoiseCanceling → Normal → NoiseCanceling

`ModularDeviceScreenLifecycleTest.a3954ModeCycleRotationRecreationAndBackgroundKeepOneSessionAndRestoreTheOriginalMode`
на эмуляторе `Pixel_8_Pro` (x86_64, API 37, AVD) открывает обычный сохранённый demo A3954 в
закрытом режиме через существующий список устройств и реальный `DeviceService` с виртуальным
транспортом. Тест проверяет:

- модельный код переведён, показаны прошивка и заряд из каталога, legacy
  `DeviceSettingsManager` не создан, а `DeviceService.isConnected` истинно;
- после перехода на страницу режимов выбран Noise canceling, затем Normal и снова Noise canceling;
  каждый переход подтверждается новой ревизией подтверждённого снимка (UI ждёт выбранную плитку и
  рост `sequence`/`revision`);
- поворот landscape→portrait, пересоздание Activity (`scenario.recreate()`),
  остановка/возобновление Activity и возврат к списку сохраняют один токен сессии и одну
  последовательность; новая сессия не открывается;
- `ModularDeviceService.subscriptionCount` после подключения равен исходному + 1 и не растёт после
  поворота, пересоздания, фона, цикла режимов и возврата к списку — ушной слушатель не дублируется.

`aConfirmedModeChangePublishedWhileStoppedAppearsOnResumeWithoutANewSubscription` переводит
Activity в `CREATED`, отправляет `ambientSoundMode=Normal` через `ModularSettingsWriter` и ждёт
подтверждённую новую ревизию, пока Activity остановлена. После `RESUMED` UI показывает выбранную
плитку Normal без новой сессии/подписки; токен и `subscriptionCount` не меняются.

`ModularCatalogTest` и Rust `catalog_tests::a3954_mode_write_restores_the_remembered_strength_through_the_shared_catalog`
покрывают запись A3954 через общий каталог, свежее подтверждение и восстановление запомненной
силы.

### A3062: собственные подрежимы и их доступность

Rust `catalog_tests::a3062_submodes_come_from_its_catalog_and_a_mode_write_is_confirmed_by_fresh_state`
открывает виртуальный A3062 через `ModularSessionService::open_with` и проверяет точные строки его
каталога: `ambientSoundMode` с вариантами `NoiseCanceling/Transparency/Normal`, `noiseCancelingMode`
с вариантами `Custom/Adaptive` (значение `Adaptive`), диапазоны `manualNoiseCanceling` и
`manualTransparency` 1–5, `windNoiseSuppression=false`, доступность `Available`, а также
подтверждённую запись `ambientSoundMode` и восстановление Normal. Модель A3062 не имеет
позиционной шкалы A3954.

`ModularDeviceSettingsScreenUiTest.a3062SubmodesFollowItsCatalogAndTheSharedModeVisibility` на
эмуляторе показывает тот же каталог на существующей странице режимов: в Normal подрежим скрыт;
после выбора Noise canceling появляется `noiseCancelingMode`, а `manualNoiseCanceling` скрыт при
`Adaptive`; после подтверждённого `Custom` сила появляется. Наблюдается общее правило видимости
режимов, без строк A3954.

### A3949: без чужих элементов, кривая только для чтения

Rust `catalog_tests::a3949_catalog_contains_only_its_own_rows_and_keeps_the_read_only_curve`
открывает виртуальный A3949 и сверяет точный список из 20 строк каталога; строк
`ambientSoundMode`, `noiseCancelingMode`, `transparencyMode`, `manualNoiseCanceling`,
`manualTransparency`, `ldac`, `sideTone` нет. Кривая `volumeAdjustments` имеет
`ReadOnly { ModelWithoutWrite }`; остальные строки `Available`. Существующий
`a_read_only_a3949_equalizer_is_read_only_with_the_shared_reason_and_sends_no_frame` подтверждает,
что запись этой кривой отклоняется до кадра.

`ModularDeviceSettingsScreenUiTest.a3949ShowsNoForeignModeOrLdacAndKeepsItsCurveReadOnly` на
ручном Compose-снимке, повторяющем форму проверенного виртуального A3949-каталога, проверяет на
эмуляторе отсутствие заголовка режимов, шума и LDAC, наличие read-only кривой с причиной «модель не
поддерживает изменение» и отсутствие строк чужих моделей и скрытого импорта профилей. Это проверка
UI-поведения, не интерактивный production-flow A3949: полные 20 строк, их значения и доступность
доказываются Rust `catalog_tests` через `open_with`; Compose-фикстуры A3062/A3949 — ручные
сокращённые снимки, а не источник исчерпывающего состава каталога.

### Ожидание, подтверждение, отказ, потеря и повторная синхронизация

- `ModularSettingsWriterTest` (JVM): вызов `writeSetting` получает показанные токен и ревизию;
  запрошенное значение — только pending; `Applied`, `Rejected`, `Unconfirmed`, `Accepted` не
  подменяют подтверждённый снимок; запись до готовности отклоняется без вызова; поздний результат
  заменённой сессии/нового выбора отбрасывается; пакет из шкалы использует свежую ревизию для
  второго поля. `aBatchKeepsPendingAcrossTheFreshStateWaitAndRejectsAConcurrentSubmit` держит
  pending на весь batch, не запускает конкурентный `submit` до свежей ревизии и затем отправляет
  второй шаг только с ней.
- `OpenSCQ30RootViewModelTest` (JVM): состояние не показывается до принадлежности цели и новой
  последовательности/`targetKey`; при смене устройства старый снимок не попадает в новую карточку,
  включая его новую sequence после уже изменённого target; Retry идёт в координатор с показанной
  ревизией; повторный выбор активного устройства не открывает сессию; Forget принятой цели без
  локального выбора останавливает службу.
- `ModularDeviceSettingsScreenUiTest.modeControlsShowWaitingConfirmedAndLostStatesWithoutOptimisticValues`
  (эмулятор): pending-маркер отключён и не становится подтверждённым значением; `Unconfirmed`
  возвращает прежнее подтверждённое значение и показывает типизированный текст; `Applied` меняет
  строку только вместе со свежим снимком; `Reconnecting`/`Failed` оставляют снимок, отключают
  элементы, показывают причину и Retry; свежий `Ready` снова разрешает запись.
- `anAcceptedAcknowledgementDoesNotTurnTheModeTileIntoTheRequestedValue` (эмулятор): `Accepted` не
  меняет выбранную плитку до подтверждённой ревизии.
- `aPermissionDenialFromTheServiceShowsItsTypedCauseAndRetry` (эмулятор): состояние
  `ACCESS_DENIED` показывает типизированную причину и Retry. Отказ разрешения на уровне discovery
  покрыт JVM-тестами `AndroidRfcommServiceDiscoveryTest` и
  `DeviceServiceConnectionsTest`/`ModularCatalogTest`; отзыв системного разрешения на лету в
  instrumentation-процессе не выполнялся (см. ограничения).
- Восстановление/потеря связи в реальном координаторе по-прежнему покрыты JVM-тестами #422;
  эмуляторный Compose-тест проверяет отображение этих состояний и возврат к записи на свежем
  `Ready`.
- `ModularDeviceSettingsContentTest` проверяет, что локальное действие
  `importCustomEqualizerProfiles` отсутствует и в `byCategory`, и в плоском `settings`; ожидаемый
  список остальных строк задан литерально, а фикстура A3062 использует реальные
  `Custom/Adaptive`, `Adaptive`, `Normal` и диапазоны 1–5.

### Доступность

`ModularDeviceSettingsScreenUiTest.lightDarkLargeFontAndSemanticsKeepTheScreenUsable` проверяет
светлую и тёмную темы, масштаб шрифта 2x, заголовки/подписи, content descriptions действий и
доступные radio-контролы. `russianResourcesLocalizeTheStandardScreenChromeAndActions` проверяет
русские ресурсы заголовка, прошивки, навигации и действий. `SoundNavigationTest` и остальные
прежние тесты продолжают проверять существующую локализацию и семантику. Отдельный запуск
TalkBack-сервиса на эмуляторе не автоматизирован; проверены семантические свойства Compose,
которые использует TalkBack.

## Команды и результаты

| Проверка                                                                                   | Результат                                                           |
| ------------------------------------------------------------------------------------------ | ------------------------------------------------------------------- |
| `cargo fmt --all --check`                                                                  | PASS                                                                |
| `cargo test --locked -p openscq30-android -p openscl4-profiles`                            | PASS: 97 + 4 тестов                                                 |
| `cargo test --locked -p openscl4-models -p openscl4-session -p openscl4-transport-mock`    | PASS                                                                |
| `cargo test --locked -p openscl4-diagnostics`                                              | PASS                                                                |
| `cargo test --locked -p openscl4-protocol --test conformance`                              | PASS                                                                |
| `cargo clippy --locked --all-targets -p openscq30-android -p openscq30-lib -- -D warnings` | PASS                                                                |
| `cargo clippy --locked -p openscq30-cli --all-targets -- -D warnings`                      | PASS                                                                |
| `python -m unittest discover -s scripts/tests`                                             | PASS: 219 тестов                                                    |
| `python scripts/model_parity_surfaces.py --check`                                          | PASS                                                                |
| `python scripts/model_parity_android.py --check`                                           | PASS: A0 green, 281 блокирующий элемент остаётся для A6             |
| `python scripts/model_parity_android.py --check --strict`                                  | ожидаемо FAIL: 194 row gap + 87 capabilityGap, как до #424          |
| ktlint 1.8.0 по изменённым Kotlin-файлам                                                   | PASS                                                                |
| Prettier по изменённым Markdown                                                            | PASS                                                                |
| `:app:generate-uniffi-bindings-debug-x86_64`                                               | PASS (без изменений UniFFI-поверхности)                             |
| `:buildSrc:test :app:testX86_64DebugUnitTest`                                              | PASS: 565 JVM-тестов                                                |
| assemble x86_64 debug / compile androidTest                                                | PASS                                                                |
| `:app:connectedX86_64DebugAndroidTest` (весь набор, `uiTimeoutMillis=60000`)               | PASS: 41 тест, 0 failures (8 Compose UI + 2 lifecycle + 31 прежний) |

Логи запуска хранятся вне репозитория в `D:\OpenSCL4-target\android-424-screen`; в отчёт и PR
попали только команды, результаты и обезличенные имена тестов. MAC, серийники и имена источников не
публикуются.

В прогоне до исправлений ревью первый полный эмуляторный запуск дал один несвязанный флейк существующего
`NotificationTest.disconnectsAndClosesNotificationWhenDisconnectIsClicked` (`UiAutomator`
`StaleObjectException`); изолированный повтор `NotificationTest` прошёл (3/3), затем полный набор
был повторён и прошёл 40/40. После исправлений ревью полный набор прошёл 41/41 с первого запуска.
Изменений в `NotificationTest` или настройках уведомлений этот PR не делает.

## Матрица

Изменены только шесть пояснений `gap` у строк `read-settings`/`write-settings` для A3954, A3062
и A3949 в `docs/model-parity-android.json`: в них записаны новые доказательства #424 и остаточные
семейные/поверхностные проверки. Статусы строк, `capabilityGaps`, исключения, Desktop/CLI-матрица
и `model-parity-surfaces.json` не менялись. `verified` не добавлялись: строка модели покрывает всю
операцию, а #425–#430 и общая приёмка 40 кодов #431 ещё впереди. A0 остаётся зелёным, A6 strict —
ожидаемо красным (281 элемент).

## Ограничения

- Физический телефон и headphones не использовались: аппаратная приёмка остаётся в #276.
- A3062/A3949 проверены через Rust-виртуальные seam'ы (`open_with`); UI — Compose-тестами на
  ручных сокращённых снимках, повторяющих проверенные ID, категории и режимные опции. Это
  доказательство UI-поведения, не интерактивный production service-flow и не исчерпывающий состав
  каталога: полные строки, значения и доступность доказываются Rust `catalog_tests`; продакшн-мост
  умеет открывать только виртуальный demo A3954 и реальный RFCOMM.
- Отзыв системного разрешения на лету не автоматизирован; типизированное состояние отказа
  проверено Compose-тестом, а discovery-отказ — JVM-тестами.
- Быстрые пресеты (#426), локальные профили эквалайзера (#425/#426), настройки уведомлений (#430)
  и полный паритет 40 моделей (#431) не входят в #424 и в закрытом штатном экране не
  показываются как готовые.
- Самопроверка не является независимым ревью; независимое ревью и приёмка организуются
  координатором отдельно.
