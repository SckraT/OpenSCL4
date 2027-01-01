package io.github.sckrat.openscl4.gradle

import java.io.File
import org.gradle.api.GradleException
import org.junit.Assert.assertFalse
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

class ConnectedTestResultsTest {
    @get:Rule
    val resultsDir = TemporaryFolder()

    @Test
    fun aDeviceThatRanNoTestsFailsTheRun() {
        writeResult("Pixel 8 Pro - 16", tests = 0)

        val error = assertThrows(GradleException::class.java) { requireConnectedTestsRan(resultsDir.root) }

        assertTrue(error.message!!, error.message!!.contains("Pixel 8 Pro - 16"))
    }

    @Test
    fun onlyTheDeviceThatRanNoTestsIsNamed() {
        writeResult("Pixel 8 Pro - 16", tests = 0)
        writeResult("Pixel_8_Pro(AVD) - 17", tests = 30)

        val error = assertThrows(GradleException::class.java) { requireConnectedTestsRan(resultsDir.root) }

        assertFalse(error.message!!, error.message!!.contains("Pixel_8_Pro(AVD) - 17"))
    }

    @Test
    fun aRunWithTestsOnEveryDevicePasses() {
        writeResult("Pixel 8 Pro - 16", tests = 30)
        writeResult("Pixel_8_Pro(AVD) - 17", tests = 30)

        requireConnectedTestsRan(resultsDir.root)
    }

    @Test
    fun aRunWithoutResultsFails() {
        assertThrows(GradleException::class.java) { requireConnectedTestsRan(resultsDir.root) }
    }

    @Test
    fun aSkippedTestDoesNotCountAsACompletedRun() {
        File(resultsDir.root, "TEST-Pixel.xml").writeText(
            """
            <testsuite tests="1" failures="0" errors="0" skipped="1">
                <testcase classname="LifecycleTest" name="rotate"><skipped /></testcase>
            </testsuite>
            """.trimIndent(),
        )

        assertThrows(GradleException::class.java) { requireConnectedTestsRan(resultsDir.root) }
    }

    @Test
    fun aPositiveCountWithoutAnyTestCasesCannotPass() {
        File(resultsDir.root, "TEST-Pixel.xml").writeText("""<testsuite tests="1" />""")

        assertThrows(GradleException::class.java) { requireConnectedTestsRan(resultsDir.root) }
    }

    @Test
    fun otherTestsCannotStandInForAnExplicitlyRequestedMethod() {
        writeResult("Pixel", tests = 1)

        assertThrows(GradleException::class.java) {
            requireConnectedTestsRan(resultsDir.root, "LifecycleTest#rotate")
        }
    }

    @Test
    fun aMixedClassAndMethodFilterRequiresExactlyTheRequestedTestsOnEachDevice() {
        File(resultsDir.root, "TEST-Pixel.xml").writeText(
            """
            <testsuite tests="3" failures="0" errors="0" skipped="0">
                <testcase classname="app.LifecycleTest" name="rotate" />
                <testcase classname="app.LifecycleTest" name="resume" />
                <testcase classname="app.SurfacesTest" name="notification" />
            </testsuite>
            """.trimIndent(),
        )

        val methods = "app.LifecycleTest#rotate,app.LifecycleTest#resume"
        val filter = "$methods,app.SurfacesTest"
        requireConnectedTestsRan(resultsDir.root, filter)
        requireConnectedTestsRan(resultsDir.root, "app.LifecycleTest,app.SurfacesTest")
        assertThrows(GradleException::class.java) {
            requireConnectedTestsRan(resultsDir.root, "app.LifecycleTest#rotate")
        }
        assertThrows(GradleException::class.java) {
            requireConnectedTestsRan(resultsDir.root, "$filter,app.MissingTest")
        }

        writeResult("Emulator", tests = 1)
        val error = assertThrows(GradleException::class.java) {
            requireConnectedTestsRan(resultsDir.root, filter)
        }
        assertTrue(error.message!!, error.message!!.contains("Emulator"))
        assertFalse(error.message!!, error.message!!.contains("Pixel"))
    }

    @Test
    fun incompleteOrRepeatedCasesFailEvenWithASuccessfulSummary() {
        val report = File(resultsDir.root, "TEST-Pixel.xml")
        for (marker in listOf("failure", "error", "skipped")) {
            report.writeText(
                """
                <testsuite tests="1">
                    <testcase classname="AppTest" name="rotate"><$marker /></testcase>
                </testsuite>
                """.trimIndent(),
            )
            assertThrows(GradleException::class.java) { requireConnectedTestsRan(resultsDir.root) }
        }

        val case = """<testcase classname="AppTest" name="rotate" />"""
        report.writeText("""<testsuite tests="2">$case$case</testsuite>""")
        assertThrows(GradleException::class.java) { requireConnectedTestsRan(resultsDir.root, "AppTest#rotate") }
    }

    @Test
    fun listingTestsIsNotAnExecution() {
        assertThrows(GradleException::class.java) {
            prepareConnectedTests(resultsDir.root, logOnly = true)
        }
        assertThrows(GradleException::class.java) {
            prepareConnectedTests(resultsDir.root, listForOrchestrator = true)
        }
    }

    @Test
    fun aPreviousInvocationCannotPassWhenTheCurrentOneCrashesBeforeWritingAReport() {
        val variant = resultsDir.newFolder("debug")
        val nested = File(variant, "device").apply { mkdir() }
        val stale = File(nested, "TEST-Pixel.xml")
        stale.writeText("""<testsuite tests="1"><testcase classname="AppTest" name="rotate" /></testsuite>""")
        val otherVariant = resultsDir.newFile("TEST-other.xml")
        val log = resultsDir.newFile("debug/device/test.log")
        requireConnectedTestsRan(variant, "AppTest#rotate")

        prepareConnectedTests(variant)

        assertThrows(GradleException::class.java) { requireConnectedTestsRan(variant, "AppTest#rotate") }
        assertTrue(otherVariant.exists())
        assertTrue(log.exists())
    }

    private fun writeResult(device: String, tests: Int) {
        File(resultsDir.root, "TEST-$device.xml").writeText(
            buildString {
                appendLine("""<testsuites tests="$tests" failures="0" errors="0" skipped="0">""")
                appendLine("""<testsuite name="LifecycleTest" tests="$tests">""")
                repeat(tests) { appendLine("""<testcase classname="LifecycleTest" name="test$it" />""") }
                appendLine("</testsuite></testsuites>")
            },
        )
    }
}
