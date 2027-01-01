@file:OptIn(ExperimentalMaterial3Api::class)

package io.github.sckrat.openscl4.ui.deviceselection

import android.Manifest
import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.provider.Settings
import androidx.activity.compose.LocalActivity
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.hilt.lifecycle.viewmodel.compose.hiltViewModel
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.navigation.NavHostController
import androidx.navigation.compose.NavHost
import androidx.navigation.compose.composable
import androidx.navigation.compose.rememberNavController
import androidx.navigation.toRoute
import com.google.accompanist.permissions.ExperimentalPermissionsApi
import com.google.accompanist.permissions.isGranted
import com.google.accompanist.permissions.rememberPermissionState
import io.github.sckrat.openscl4.R
import io.github.sckrat.openscl4.features.modular.SavedDevicesFailure
import io.github.sckrat.openscl4.features.phonelink.BluetoothAccess
import io.github.sckrat.openscl4.lib.bindings.AndroidDatabaseRecoveryCandidate
import io.github.sckrat.openscl4.lib.wrapper.ConnectionDescriptor
import io.github.sckrat.openscl4.lib.wrapper.PairedDevice
import io.github.sckrat.openscl4.ui.deviceselection.screens.AppInfoScreen
import io.github.sckrat.openscl4.ui.deviceselection.screens.DeviceListingScreen
import io.github.sckrat.openscl4.ui.deviceselection.screens.SelectDeviceForPairingScreen
import io.github.sckrat.openscl4.ui.deviceselection.screens.SelectModelForPairingScreen
import io.github.sckrat.openscl4.ui.modular.DemoSessionScreen
import io.github.sckrat.openscl4.ui.settings.SettingsPage
import io.github.sckrat.openscl4.ui.utils.NavTransitions
import io.github.sckrat.openscl4.ui.utils.PermissionCheck
import kotlinx.serialization.Serializable

@OptIn(ExperimentalPermissionsApi::class)
@Composable
fun DeviceSelectionScreen(
    onDeviceSelected: (device: PairedDevice) -> Unit,
    onDeviceConnectRequested: (device: PairedDevice) -> Unit = onDeviceSelected,
    viewModel: DeviceSelectionViewModel = hiltViewModel(),
    onDeviceUnpaired: (PairedDevice) -> Unit = {},
    activeDevice: ActiveDevice? = null,
    // the app settings opened from the list are about the device the app controls, exactly as from the device screen
    soundModesViewApplies: Boolean,
    systemBatteryApplies: Boolean = true,
    systemBatteryTwsApplies: Boolean = false,
) {
    val bluetoothPermission = if (Build.VERSION.SDK_INT >= 31) {
        Manifest.permission.BLUETOOTH_CONNECT
    } else {
        Manifest.permission.BLUETOOTH
    }
    val bluetoothPermissionState = rememberPermissionState(bluetoothPermission)
    val pairedDevices = viewModel.pairedDevices.collectAsState().value
    val hasSavedDevices = !pairedDevices.isNullOrEmpty()
    val catalogFailure by viewModel.catalogFailure.collectAsState()
    if (catalogFailure != null) {
        val message = when (catalogFailure) {
            SavedDevicesFailure.DATABASE_AMBIGUOUS -> R.string.saved_database_ambiguous

            SavedDevicesFailure.DATABASE_INVALID,
            SavedDevicesFailure.UNMIGRATED_SCHEMA,
            -> R.string.saved_database_invalid

            else -> R.string.saved_database_io
        }
        val candidates by viewModel.databaseCandidates.collectAsState()
        val busy by viewModel.databaseRecoveryBusy.collectAsState()
        SavedDatabaseRecoveryDialog(
            message = stringResource(message),
            candidates = candidates,
            busy = busy,
            onRecover = viewModel::recoverDatabase,
            onRetry = viewModel::refreshPairedDevices,
        )
        return
    }

    // A previous app version saved a different typed destination for the demo. Discard its
    // incompatible back stack once, then let navigation restore the current graph on recreation.
    val navController = androidx.compose.runtime.key("device-selection-v2") { rememberNavController() }
    val context = LocalContext.current
    var hasRequestedBluetooth by rememberSaveable { mutableStateOf(false) }

    LaunchedEffect(bluetoothPermissionState.status.isGranted) {
        if (bluetoothPermissionState.status.isGranted) {
            viewModel.refreshPairedDevices()
            viewModel.refreshPhoneLink()
        }
    }

    val onResolveBluetoothAccess: (BluetoothAccess) -> Unit = { access ->
        when (access) {
            BluetoothAccess.Off -> openBluetoothSettings(context)

            BluetoothAccess.PermissionDenied -> {
                if (hasRequestedBluetooth) {
                    openAppSettings(context)
                } else {
                    hasRequestedBluetooth = true
                    bluetoothPermissionState.launchPermissionRequest()
                }
            }

            BluetoothAccess.Unknown -> viewModel.refreshPhoneLink()

            BluetoothAccess.Unsupported, BluetoothAccess.Ready -> Unit
        }
    }

    // The first run still asks for the permission outright; once devices are saved, revoking it must not hide them.
    if (!bluetoothPermissionState.status.isGranted && pairedDevices != null && !hasSavedDevices) {
        PermissionCheck(
            permission = bluetoothPermission,
            prompt = stringResource(R.string.bluetooth_permission_is_required),
            onPermissionGranted = {
                viewModel.refreshPairedDevices()
                viewModel.refreshPhoneLink()
            },
        ) {
            // Granted: the list below takes over on the next recomposition.
        }
    } else {
        val needsLocationPermission = Build.VERSION.SDK_INT in Build.VERSION_CODES.Q..Build.VERSION_CODES.R
        if (needsLocationPermission) {
            PermissionCheck(
                permission = Manifest.permission.ACCESS_FINE_LOCATION,
                prompt = stringResource(R.string.location_permission_is_required),
                onPermissionGranted = { viewModel.refreshPairedDevices() },
            ) {
                DeviceSelectionContent(
                    navController,
                    viewModel,
                    onDeviceSelected,
                    onDeviceConnectRequested,
                    onDeviceUnpaired,
                    activeDevice,
                    soundModesViewApplies,
                    systemBatteryApplies,
                    systemBatteryTwsApplies,
                    onResolveBluetoothAccess,
                )
            }
        } else {
            DeviceSelectionContent(
                navController,
                viewModel,
                onDeviceSelected,
                onDeviceConnectRequested,
                onDeviceUnpaired,
                activeDevice,
                soundModesViewApplies,
                systemBatteryApplies,
                systemBatteryTwsApplies,
                onResolveBluetoothAccess,
            )
        }
    }
}

/** The explicit user choice never displays device addresses or an app-private absolute path. */
@Composable
internal fun SavedDatabaseRecoveryDialog(
    message: String,
    candidates: List<AndroidDatabaseRecoveryCandidate>,
    busy: Boolean,
    onRecover: (AndroidDatabaseRecoveryCandidate) -> Unit,
    onRetry: () -> Unit,
) {
    var selected by remember(candidates) { mutableStateOf<AndroidDatabaseRecoveryCandidate?>(null) }
    AlertDialog(
        onDismissRequest = {},
        title = { Text(stringResource(R.string.saved_database_failure_title)) },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState())) {
                Text(message)
                if (candidates.isNotEmpty()) {
                    Text(stringResource(R.string.saved_database_recovery_explanation))
                    for (candidate in candidates) {
                        Row(
                            Modifier.fillMaxWidth().selectable(
                                selected = selected == candidate,
                                enabled = !busy,
                                role = Role.RadioButton,
                                onClick = { selected = candidate },
                            ),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            RadioButton(selected = selected == candidate, onClick = null, enabled = !busy)
                            Column {
                                if (candidate.legacyFilename) {
                                    Text(stringResource(R.string.saved_database_recovery_legacy))
                                } else {
                                    Text(candidate.name)
                                }
                                Text(
                                    stringResource(
                                        R.string.saved_database_recovery_counts,
                                        candidate.devices.toLong(),
                                        candidate.profiles.toLong(),
                                        candidate.presets.toLong(),
                                    ),
                                )
                            }
                        }
                    }
                }
            }
        },
        confirmButton = {
            if (candidates.isEmpty()) {
                Button(onClick = onRetry, enabled = !busy) {
                    Text(stringResource(R.string.device_action_notification_retry))
                }
            } else {
                Button(onClick = { selected?.let(onRecover) }, enabled = selected != null && !busy) {
                    Text(stringResource(R.string.saved_database_recovery_use))
                }
            }
        },
        dismissButton = {
            if (candidates.isNotEmpty()) {
                TextButton(onClick = onRetry, enabled = !busy) {
                    Text(stringResource(R.string.device_action_notification_retry))
                }
            }
        },
    )
}

@Composable
private fun DeviceSelectionContent(
    navController: NavHostController,
    viewModel: DeviceSelectionViewModel,
    onDeviceSelected: (device: PairedDevice) -> Unit,
    onDeviceConnectRequested: (device: PairedDevice) -> Unit,
    onDeviceUnpaired: (PairedDevice) -> Unit,
    activeDevice: ActiveDevice?,
    soundModesViewApplies: Boolean,
    systemBatteryApplies: Boolean,
    systemBatteryTwsApplies: Boolean,
    onResolveBluetoothAccess: (BluetoothAccess) -> Unit,
) {
    val lifecycleOwner = LocalLifecycleOwner.current
    DisposableEffect(lifecycleOwner) {
        viewModel.startPhoneLinkMonitor()
        val observer = LifecycleEventObserver { _, event ->
            if (event == Lifecycle.Event.ON_RESUME) viewModel.refreshPhoneLink()
        }
        lifecycleOwner.lifecycle.addObserver(observer)
        onDispose {
            lifecycleOwner.lifecycle.removeObserver(observer)
            viewModel.stopPhoneLinkMonitor()
        }
    }
    LaunchedEffect(activeDevice) { viewModel.setActiveDevice(activeDevice) }
    NavHost(
        navController = navController,
        startDestination = Screen.Connect,
        enterTransition = NavTransitions.enter,
        exitTransition = NavTransitions.exit,
        popEnterTransition = NavTransitions.popEnter,
        popExitTransition = NavTransitions.popExit,
        predictivePopEnterTransition = NavTransitions.predictivePopEnter,
        predictivePopExitTransition = NavTransitions.predictivePopExit,
    ) {
        composable<Screen.Connect> {
            val activity = LocalActivity.current!!
            val state by viewModel.deviceListState.collectAsState()

            DeviceListingScreen(
                state = state,
                activeDevice = activeDevice,
                onDeviceTap = { row ->
                    when (row.tapAction) {
                        TapAction.Open -> {
                            viewModel.rememberLastDevice(row.device.macAddress)
                            onDeviceSelected(row.device)
                        }

                        TapAction.Connect, TapAction.Retry -> {
                            viewModel.rememberLastDevice(row.device.macAddress)
                            onDeviceConnectRequested(row.device)
                        }

                        TapAction.ResolveBluetoothAccess -> onResolveBluetoothAccess(state.access)

                        TapAction.None -> Unit
                    }
                },
                onBannerAction = onResolveBluetoothAccess,
                onUnpair = { device ->
                    viewModel.unpair(activity, device, onUnpaired = { onDeviceUnpaired(device) })
                },
                onAddDeviceClick = { navController.navigate(Screen.SelectModelForPairing) },
                onRefreshClick = {
                    viewModel.refreshPairedDevices()
                    viewModel.refreshPhoneLink()
                },
                onSettingsClick = { navController.navigate(Screen.Settings) },
                onInfoClick = { navController.navigate(Screen.Info) },
            )
        }

        composable<Screen.SelectDeviceForPairing> { backStackEntry ->
            val screen = backStackEntry.toRoute<Screen.SelectDeviceForPairing>()
            val activity = LocalActivity.current!!

            var isDemoMode by remember { mutableStateOf(false) }
            val devices = remember { mutableStateOf<List<ConnectionDescriptor>?>(null) }
            LaunchedEffect(screen.model, isDemoMode) {
                devices.value = viewModel.listDevices(screen.model, isDemoMode)
            }

            val devicesValue = devices.value
            SelectDeviceForPairingScreen(
                model = screen.model,
                isDemoMode = isDemoMode,
                devices = devicesValue,
                onDemoModeChange = { isDemoMode = it },
                onDescriptorSelected = {
                    viewModel.pair(
                        activity = activity,
                        pairedDevice = PairedDevice(
                            macAddress = it.macAddress,
                            model = screen.model,
                            isDemo = isDemoMode,
                        ),
                        onPaired = {
                            navController.popBackStack<Screen.Connect>(false)
                        },
                    )
                },
                onBackClick = { navController.popBackStack() },
            )
        }

        composable<Screen.SelectModelForPairing> {
            SelectModelForPairingScreen(
                onModelSelected = { navController.navigate(Screen.SelectDeviceForPairing(it)) },
                onBackClick = { navController.popBackStack() },
            )
        }

        composable<Screen.Info> {
            AppInfoScreen(onBackClick = { navController.popBackStack() })
        }

        composable<Screen.Settings> {
            SettingsPage(
                onBackClick = { navController.popBackStack() },
                onDemoSession = { navController.navigate(Screen.DemoSession) { launchSingleTop = true } },
                soundModesViewApplies = soundModesViewApplies,
                systemBatteryApplies = systemBatteryApplies,
                systemBatteryTwsApplies = systemBatteryTwsApplies,
            )
        }

        composable<Screen.DemoSession> {
            DemoSessionScreen(onBackClick = { navController.popBackStack() })
        }
    }
}

private fun openBluetoothSettings(context: Context) {
    try {
        context.startActivity(Intent(Settings.ACTION_BLUETOOTH_SETTINGS))
    } catch (_: ActivityNotFoundException) {
        context.startActivity(Intent(Settings.ACTION_SETTINGS))
    }
}

private fun openAppSettings(context: Context) {
    context.startActivity(
        Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS).apply {
            data = Uri.fromParts("package", context.packageName, null)
        },
    )
}

@Serializable
private sealed class Screen {
    @Serializable
    data object Connect : Screen()

    @Serializable
    data object SelectModelForPairing : Screen()

    @Serializable
    data class SelectDeviceForPairing(val model: String) : Screen()

    @Serializable
    data object Info : Screen()

    @Serializable
    data object Settings : Screen()

    @Serializable
    data object DemoSession : Screen()
}
