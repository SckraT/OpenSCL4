package io.github.sckrat.openscl4

import android.app.Application
import android.content.Context
import androidx.test.runner.AndroidJUnitRunner
import androidx.work.WorkManager
import dagger.hilt.android.testing.HiltTestApplication

class HiltTestRunner : AndroidJUnitRunner() {
    init {
        Native.initialize()
    }

    override fun newApplication(cl: ClassLoader?, className: String?, context: Context?): Application =
        super.newApplication(
            HiltTestApplication::class.java.classLoader,
            HiltTestApplication::class.java.name,
            context,
        )

    override fun callApplicationOnCreate(app: Application) {
        super.callApplicationOnCreate(app)
        // The manifest disables automatic startup and HiltTestApplication has no Configuration.Provider.
        WorkManager.initialize(app, widgetWorkConfiguration())
    }
}
