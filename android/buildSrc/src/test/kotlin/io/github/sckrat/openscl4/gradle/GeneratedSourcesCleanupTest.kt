package io.github.sckrat.openscl4.gradle

import java.io.File
import org.gradle.testfixtures.ProjectBuilder
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertThrows
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

class GeneratedSourcesCleanupTest {
    @get:Rule
    val temporaryFolder = TemporaryFolder()

    @Test
    fun copyNativeLibRemovesStaleLibrariesFromItsDedicatedOutput() {
        val project = ProjectBuilder.builder().withProjectDir(temporaryFolder.root).build()
        val task = project.tasks.register("copyNativeLib", CopyNativeLibTask::class.java).get()
        val outputDirectory = temporaryFolder.newFolder("native")
        val staleLibrary = outputDirectory.resolve("arm64-v8a/libopenscq30_android.so")
        staleLibrary.parentFile.mkdirs()
        staleLibrary.writeText("stale")
        val inputLibrary = temporaryFolder.newFile("libopenscl4_android.so")
        inputLibrary.writeText("current")
        task.cargoProfile.set("release")
        task.gradleBuildProfile.set("release")
        task.androidAbi.set("arm64-v8a")
        task.inputFile.set(inputLibrary)
        task.outputDirectory.set(outputDirectory)

        task.copy()

        assertFalse("The renamed native library must not leave its predecessor behind", staleLibrary.exists())
        val copiedLibrary = outputDirectory.resolve("arm64-v8a/${inputLibrary.name}")
        assertEquals("current", copiedLibrary.readText())
    }

    @Test
    fun generateUniffiBindingsRemovesStaleSourcesBeforeInvokingBindgen() {
        val project = ProjectBuilder.builder().withProjectDir(temporaryFolder.root).build()
        val task = project.tasks.register("generateUniffiBindings", GenerateUniffiBindingsTask::class.java).get()
        val outputDirectory = temporaryFolder.newFolder("uniffi")
        val staleBindings = outputDirectory.resolve("com/oppzippy/openscq30/openscq30_android.kt")
        staleBindings.parentFile.mkdirs()
        staleBindings.writeText("stale")
        task.rustWorkspaceDirectory.set(File(temporaryFolder.root, "missing-workspace"))
        task.nativeLibraryFile.set(temporaryFolder.newFile("libopenscl4_android.so"))
        task.uniffiConfigFile.set(temporaryFolder.newFile("uniffi.toml"))
        task.outputDirectory.set(outputDirectory)

        assertThrows(Exception::class.java) { task.generate() }

        assertFalse("The renamed UniFFI module must not leave stale Kotlin declarations behind", staleBindings.exists())
    }
}
