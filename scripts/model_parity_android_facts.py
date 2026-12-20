"""Describe legacy demo setting facts shared by the Android parity generator/tests.

The facts come from ``docs/model-parity-android-legacy-demo.json``: a
sanitised snapshot of the legacy demo device catalog at ROOT_SHA, checked
against the live legacy demo drivers by the Rust test
``lib/tests/android_parity_demo_catalog.rs``.  This module turns the facts into
the model-specific ``values``/``availability`` text of the manifest and is
used by the tests to independently recompute every row from that fixture.
"""

from __future__ import annotations

from collections import OrderedDict

TYPE_LABELS = {
    "information": "Information",
    "toggle": "Toggle",
    "select": "Select",
    "optionalSelect": "OptionalSelect",
    "presetEqualizerProfileSelect": "PresetEqualizerProfileSelect",
    "equalizer": "Equalizer",
    "importString": "ImportString",
    "multiSelect": "MultiSelect",
    "modifiableSelect": "ModifiableSelect",
    "i32Range": "I32Range",
    "action": "Action",
    "multiSelectWithRemove": "MultiSelectWithRemove",
    "hueColorPicker": "HueColorPicker",
    "timeOfDay": "TimeOfDay",
}
EDIT_TYPES = {
    "toggle",
    "select",
    "optionalSelect",
    "presetEqualizerProfileSelect",
    "modifiableSelect",
    "action",
}
READ_ONLY_TYPES = {
    "equalizer",
    "i32Range",
    "multiSelect",
    "multiSelectWithRemove",
    "information",
    "importString",
    "hueColorPicker",
    "timeOfDay",
}


def facts_map(settings: list[dict]) -> dict[str, dict]:
    """Index fixture settings by id, keeping their original order separately."""
    return {setting["id"]: setting for setting in settings}


def describe_types(items) -> str:
    """Summarise concrete legacy Setting types, ranges and options of one model."""
    by_type = OrderedDict()
    for setting_id, fact in items:
        by_type.setdefault(fact["type"], []).append((setting_id, fact))
    pieces = []
    for type_key, group in by_type.items():
        label = TYPE_LABELS.get(type_key, type_key)
        if type_key in ("select", "optionalSelect"):
            option_groups = OrderedDict()
            for setting_id, fact in group:
                options = tuple(fact.get("options", []))
                option_groups.setdefault(options, []).append(setting_id)
            parts = []
            for options, ids in option_groups.items():
                option_text = "|".join(options) if options else "вариантов в demo нет"
                parts.append(f"{', '.join(ids)} [{option_text}]")
            pieces.append(f"{label} ({len(group)}): " + "; ".join(parts))
        elif type_key == "i32Range":
            parts = []
            for setting_id, fact in group:
                parts.append(
                    f"{setting_id} [{fact.get('start')}..{fact.get('end')}, "
                    f"шаг {fact.get('step')}]"
                )
            pieces.append(f"{label} ({len(group)}): " + "; ".join(parts))
        elif type_key == "equalizer":
            parts = []
            for setting_id, fact in group:
                bands = fact.get("bandHz", [])
                parts.append(
                    f"{setting_id} [{len(bands)} полос "
                    f"{bands[0]}–{bands[-1]} Гц, {fact.get('min')}..{fact.get('max')}, "
                    f"fractionDigits={fact.get('fractionDigits')}]"
                )
            pieces.append(f"{label} ({len(group)}): " + "; ".join(parts))
        elif type_key == "presetEqualizerProfileSelect":
            parts = []
            for setting_id, fact in group:
                bands = fact.get("bandHz", [])
                parts.append(
                    f"{setting_id} [{len(bands)} полос, "
                    f"{fact.get('min')}..{fact.get('max')}, "
                    f"{fact.get('presetCount')} пресетов]"
                )
            pieces.append(f"{label} ({len(group)}): " + "; ".join(parts))
        elif type_key in ("multiSelect", "multiSelectWithRemove"):
            parts = []
            for setting_id, fact in group:
                count = fact.get("optionCount", 0)
                if count:
                    if type_key == "multiSelectWithRemove":
                        suffix = f" [{count} peer-записей (значения скрыты)]"
                    else:
                        suffix = f" [{count} вариантов (значения скрыты)]"
                else:
                    suffix = ""
                parts.append(f"{setting_id}{suffix}")
            pieces.append(f"{label} ({len(group)}): " + ", ".join(parts))
        else:
            pieces.append(
                f"{label} ({len(group)}): "
                + ", ".join(setting_id for setting_id, _fact in group)
            )
    return "; ".join(pieces)


def setting_control(facts: dict[str, dict], setting_id: str) -> str:
    """The shared controls.rs dependency rule evaluated on the demo snapshot."""
    if setting_id == "spatialAudioMusicMode":
        mode = facts.get("spatialAudioMode")
        if mode is not None and mode.get("value") != "Music":
            return "Hidden"
    parent = {
        "easyChatWaitTime": "easyChat",
        "limitHighVolumeDbLimit": "limitHighVolume",
        "limitHighVolumeRefreshRate": "limitHighVolume",
        "spatialAudioMode": "spatialAudio",
        "spatialAudioMusicMode": "spatialAudio",
    }.get(setting_id)
    if parent is None:
        return "Enabled"
    parent_fact = facts.get(parent)
    if (
        parent_fact is not None
        and parent_fact.get("type") == "toggle"
        and parent_fact.get("value") is True
    ):
        return "Enabled"
    return "Disabled"


def presentation_text(ids: list[str], facts: dict[str, dict]) -> str:
    hidden = []
    disabled = []
    for setting_id in ids:
        control = setting_control(facts, setting_id)
        if control == "Hidden":
            hidden.append(setting_id)
        elif control == "Disabled":
            disabled.append(setting_id)
    return (
        "clientSettingsPresentation в demo-снимке: Hidden: "
        + (", ".join(hidden) if hidden else "нет")
        + "; Disabled: "
        + (", ".join(disabled) if disabled else "нет")
    )


def tws_text(scope_caps: list[str], has_tws: bool, label: str) -> str:
    both = [
        setting_id
        for setting_id in (
            "presetEqualizerProfile",
            "customEqualizerProfile",
            "volumeAdjustments",
        )
        if setting_id in scope_caps
    ]
    has_ldac = "ldac" in scope_caps
    if not has_tws:
        return (
            "TwsStatus модель не сообщает — RequiresBothEarbuds не применяется "
            f"(все {len(scope_caps)} возможностей {label} Available)"
        )
    gated = []
    if both:
        gated.append(", ".join(both) + " → Unavailable(RequiresBothEarbuds)")
    if has_ldac:
        gated.append("ldac → ReadOnly(RequiresBothEarbuds)")
    if not gated:
        return (
            f"TwsStatus=Disconnected не гейтит ни одной из {len(scope_caps)} "
            f"возможностей {label} (Available)"
        )
    other = len(scope_caps) - len(both) - (1 if has_ldac else 0)
    return (
        "TwsStatus=Disconnected: "
        + "; ".join(gated)
        + f"; остальные {other} — Available (всего {len(scope_caps)} возможностей {label})"
    )


def type_counts_text(facts: dict[str, dict]) -> str:
    counts = OrderedDict()
    for fact in facts.values():
        label = TYPE_LABELS.get(fact["type"], fact["type"])
        counts[label] = counts.get(label, 0) + 1
    return ", ".join(f"{label} {count}" for label, count in counts.items())


def _items(settings: list[dict], ids: set[str] | None = None) -> list[tuple[str, dict]]:
    return [
        (setting["id"], setting)
        for setting in settings
        if ids is None or setting["id"] in ids
    ]


def _actions_text(actions: list[str]) -> str:
    return ", ".join(actions) if actions else "нет"


def read_values_text(driver: str, settings: list[dict]) -> str:
    return (
        f"Legacy Setting по demo-снимку {driver}: {describe_types(_items(settings))}. "
        "Показываются clientDisplayedSettings; SettingGroup раскладывает по группам "
        "в порядке устройства."
    )


def read_availability_text(
    all_caps: list[str], has_tws: bool, facts: dict[str, dict]
) -> str:
    return (
        f"clientSettingAvailability: {tws_text(all_caps, has_tws, 'модели')}. "
        f"{presentation_text(all_caps, facts)}. "
        "Recovering/Lost → LocalSettingsReadOnly; до снимка — Unavailable(NoDeviceState)."
    )


def write_values_text(driver: str, writable: list[str], actions: list[str], settings: list[dict]) -> str:
    write_items = _items(settings, set(writable))
    return (
        f"Запись по demo-снимку {driver} (controls+actions, {len(writable)}): "
        f"{describe_types(write_items)}. Результат: WriteOutcome.Applied/"
        "Rejected(observed)/TimedOut/Disconnected/UnsupportedInState(reason); "
        "Applied ждёт подтверждённого значения не дольше 2 с "
        "(CONFIRMED_STATE_TIMEOUT_MS); Action-настройки "
        f"({_actions_text(actions)}) отправляют true и не имеют "
        "читаемого значения."
    )


def write_availability_text(
    writable: list[str],
    has_tws: bool,
    actions: list[str],
    facts: dict[str, dict],
) -> str:
    return (
        "Запись только для controls и actions (information не пишется): "
        f"{tws_text(writable, has_tws, 'записи')}. "
        f"{presentation_text(writable, facts)}. "
        "isSettingEditorEnabled блокирует Disabled/Hidden/pending; "
        f"actions: {_actions_text(actions)}; "
        "Recovering/Lost → LocalSettingsReadOnly."
    )


def notification_values_text(all_caps: list[str], facts: dict[str, dict]) -> str:
    return (
        "Уведомление: device.setting(settingId) → translateSettingId/translateValue("
        "setting, setting.toValue()); избранная настройка выбирается из "
        f"{len(all_caps)} возможностей модели (типы demo-снимка: {type_counts_text(facts)}); "
        "отсутствующая в снимке настройка пропускается."
    )


def notification_availability_text(
    code: str, all_caps: list[str], has_tws: bool, facts: dict[str, dict]
) -> str:
    return (
        f"До двух избранных настроек из {len(all_caps)} ids снимка модели {code}; "
        f"{tws_text(all_caps, has_tws, 'модели')}; {presentation_text(all_caps, facts)}; "
        "Recovering/Lost → причина вместо значений."
    )


def widget_values_text(code: str, settings: list[dict]) -> str:
    editable_items = [
        (setting["id"], setting)
        for setting in settings
        if setting["type"] in EDIT_TYPES
    ]
    readonly_items = [
        (setting["id"], setting)
        for setting in settings
        if setting["type"] in READ_ONLY_TYPES
    ]
    return (
        f"widgetSettings({code}): редактирует ({len(editable_items)}): "
        f"{describe_types(editable_items)}; только читает ({len(readonly_items)}): "
        f"{describe_types(readonly_items)}. Возможности вне выбранных settingIds "
        "не показываются; widgetSettings отбрасывает HIDDEN/DISABLED."
    )


def widget_availability_text(
    code: str, all_caps: list[str], has_tws: bool, facts: dict[str, dict]
) -> str:
    return (
        f"Виджет читает снимок settingsByCategory для выбранных settingIds модели {code}; "
        f"widgetSettings отбрасывает HIDDEN/DISABLED ({presentation_text(all_caps, facts)}); "
        f"{tws_text(all_caps, has_tws, 'модели')}; "
        "различает Available/ReadOnly/Unavailable с причиной; Recovering/Lost → "
        "состояние восстановления/потери."
    )
