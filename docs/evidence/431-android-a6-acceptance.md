# Android A6 — виртуальная приёмка #431

Исполняемая ревизия [`1c6f8c0b1d620091f7d6bab553697082fc250391`](https://github.com/SckraT/OpenSCL4/commit/1c6f8c0b1d620091f7d6bab553697082fc250391) на базе [`06b21b942`](https://github.com/SckraT/OpenSCL4/commit/06b21b94232d1ef0714740a2a96141a6e408a531) включает исправления #481 и стек трея #482. После прогона в PR добавлена только документация. Ссылки на проверки итоговой головы PR и SHA кандидата публикуются в [#431](https://github.com/SckraT/OpenSCL4/issues/431). Предыдущие замеры и происхождение эталонов сохранены в [журнале A6](431-android-parity.md).

## Что подтверждено

[Матрица Android](../model-parity-android.json) содержит 40 кодов из шести семейств и **194/194 verified** (160 строк моделей и 34 строки приложения). Все 82 записи `capabilityGaps` разрешены. Открытых пробелов и исключений целых строк нет. Единственное [согласованное исключение](../model-parity-android-exceptions.md) — `AEXC-001` по OD-001 (#138), 123 применения к чтению `serialNumber` и `caseSerialNumber`. Остальные возможности этих строк проверяются полностью.

Строгий шаг [Android CI](../../.github/workflows/test-android.yml) проверяет операции и ссылки на тесты. Отрицательные тесты `test_registry_mutations_reject_duplicates_unknown_ids_and_bad_test` и `test_unknown_operation_and_call_site_are_reported` отвергают испорченную ссылку и неизвестную операцию в тестовых данных. Матрицы Desktop и CLI не менялись.

В [Rust-мосте](../../android/src/modular/parity_tests.rs) тест `all_forty_models_match_the_reference_snapshot_availability_and_publish_the_surface_fixture` сравнивает доступность с эталоном для каждого кода. `every_other_model_round_trips_its_declared_control_without_retrying` и специализированные тесты проверяют записи. Виртуальный транспорт проверяет маршрут команд. Источники ожиданий — legacy, обезличенные захваты и отдельно описанные реконструкции по [решению владельца](https://github.com/SckraT/OpenSCL4/issues/431#issuecomment-7800235061). Синтетический ответ сам по себе не подтверждает поведение прошивки.

| Семейство        | Проверенный пример                                                                                                 | Тест                                                                                                                                                                                  |
| ---------------- | ------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| singleState      | A3028/A3029 без поля автоотключения отказывают до отправки                                                         | `a3028_and_a3029_60_byte_states_omit_auto_power_off_and_refuse_before_a_frame`                                                                                                        |
| singleWithPeers  | A3062 сохраняет пользовательский EQ при смене режима                                                               | `a_custom_curve_survives_a_mode_change_on_a3954_and_a3062`                                                                                                                            |
| dualState        | A3949 с одним наушником отклоняет запись при смене host на свежем чтении                                           | `a3949_one_earbud_refuses_a_host_side_change_on_the_fresh_read_before_a_frame`                                                                                                        |
| dualWithPeers    | A3954 меняет и возвращает режим. Метаданные сервиса различают D1202 и D1202C, при неоднозначности запись запрещена | `virtual_a3954_opens_changes_restores_and_closes`, `the_service_uuid_metadata_selects_the_d1202_family_code`, `a_non_discriminating_family_service_stays_read_only_without_any_write` |
| separateIdentity | A3931/A3935 на реконструкции подтверждают изменение жеста, отказ отключения и возврат                              | `a3931_a3935_enabled_reconstruction_confirms_writes_refuses_disable_and_restores`                                                                                                     |
| specialized      | D1301 подтверждает изменение и возврат таймера                                                                     | `d1301_timer_writes_publish_confirmed_revisions_and_stay_reversible`                                                                                                                  |

JVM-тест `A3955ImmersiveExperienceEndToEndTest.lostAcknowledgementIsUnconfirmedAndItsLateFrameCannotConfirmOrResendTheNextAction` проверяет потерю ACK и запоздалый ответ. Для A3955 ACK означает `Accepted`, фактическое состояние остаётся неизвестным. Проверки пресетов #426/#430 включают `a_stale_revision_stored_preset_is_rejected_before_any_frame` и `an_unchanged_record_applies_and_reports_the_version_it_validated`. Стандартный экран по-прежнему не обновляет отметку о применении из уведомления или пилота, как описано в [контракте Android](../android-interface.md).

Восстановление соединения без открытого экрана проверяют JVM-наборы `AutoConnectCoordinatorRecoveryTest` и `AutoConnectCoordinatorTargetTest`. Сценарий `d1202cToD1202RecoveryUsesTheCurrentUuidThroughTheRealSessionBinding` проходит через сгенерированный мост с новым UUID. На эмуляторе отдельно проверяются возобновление Activity, сохранение подтверждённых значений и запрет записи при восстановлении.

## Воспроизведение

Windows, Rust 1.99.1, JBR 25.0.3 локально, JDK 21 в CI. Для Android нужны SDK 37, NDK 29.0.14206865 и cargo-ndk. Включить один тестовый AVD Pixel 8 Pro, Android 17 (API 37), x86_64. Команды запускаются из корня с настроенными SDK и JDK.

```powershell
$env:CARGO_PROFILE_DEV_DEBUG = '0'
python -B scripts/model_parity_surfaces.py --check
python -B scripts/model_parity_android.py --check
python -B scripts/model_parity_android.py --check --strict
python -B -m unittest discover -s scripts/tests -p 'test_model_parity_android*.py'
python -B -m unittest discover -s scripts/tests
cargo test --locked -p openscq30-android -p openscl4-profiles -p openscl4-diagnostics -p openscl4-protocol --no-fail-fast
Set-Location android
.\gradlew.bat :buildSrc:test :app:generate-uniffi-bindings-debug-x86_64 :app:testX86_64DebugUnitTest :app:assembleX86_64Debug :app:assembleX86_64DebugAndroidTest :app:connectedX86_64DebugAndroidTest '-Pandroid.testInstrumentationRunnerArguments.uiTimeoutMillis=60000'
```

- **Хост** — 161 тест Android-матрицы в Python (часть полного набора CI), Rust-мост 238, профили и миграция 20, диагностика и приватность 57, протокол 9, включая корпус из 503 кадров. На Windows исходная проверка снимка упала из-за CRLF. Теперь Git выдаёт этот JSON с LF даже при `core.autocrlf=true`. Содержимое эталона и побайтовое сравнение сохранены.
- **Сборка и JVM** — генерация UniFFI и обе debug-сборки прошли. XML-отчёты содержат 4 теста buildSrc, 694 JVM и 20 Robolectric без пропусков.
- **Эмулятор** — при первом запуске прошли 80/81. В `NotificationTest.quickPresetButtonsWork` на нажатии «Редактировать» возникло `Failed to inject touch input`. Повтор полного набора на том же SHA с теми же параметрами прошёл **81/81**, без пропусков. Таймауты и проверки между запусками не менялись.
- **Телефон** — физический Bluetooth, обновление поверх установленной 1.x и поведение системных поверхностей на телефоне остаются в [#276](https://github.com/SckraT/OpenSCL4/issues/276).

## Маршрут команд на эмуляторе

`ModularDeviceScreenLifecycleTest` проходит штатный выбор виртуальной A3954, Compose → служба → UniFFI → Rust-сессия, проверяет отсутствие legacy `DeviceSettingsManager`, смену и возврат режима, поворот, пересоздание, фон и повторный вход. `ModularSystemSurfacesInstrumentedTest` проверяет уведомление, виджет Glance и плитку LDAC с проверкой ревизии. Это не ручная проверка каждой оболочки Android.

[ModularTargetReplacementTest](../../android/app/src/androidTest/java/com/oppzippy/openscq30/features/modular/ModularTargetReplacementTest.kt) проверяет границу службы отдельно от UI. В тесте заменён только RFCOMM-коннектор. После отмены первого открытия тест дожидается выхода из него и открывает вторую цель. Отказ в разрешении остаётся типизированной ошибкой подключения. Старая команда LDAC получает отказ по токену. За две попытки зарегистрированы две подписки суммарно и ноль отправок, при закрытии сохраняется причина сбоя. Автоматического перехода на demo нет.

## Передача в #276

Использовать [порядок обновления и проверки](431-android-parity.md#передача-276) на принятой ревизии. Собрать arm64-v8a с действующей подписью, сверить applicationId, сертификат и рост versionCode. Установить поверх 1.x, сохранив устройства, EQ, пресеты, слоты уведомлений и виджет. В Settings явно включить **Modular session (closed pilot)** и выбрать сохранённую реальную A3954. Проверить возврат настроек, восстановление RFCOMM при активном ACL и блокировку устаревших команд. Зафиксировать SHA исходников и APK, API/ABI и обезличенный результат. Значение по умолчанию и legacy остаются без изменений.
