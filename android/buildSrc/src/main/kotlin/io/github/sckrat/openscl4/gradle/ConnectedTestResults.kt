package io.github.sckrat.openscl4.gradle

import java.io.File
import java.nio.file.Files
import java.nio.file.LinkOption
import javax.xml.parsers.DocumentBuilderFactory
import org.gradle.api.GradleException
import org.w3c.dom.Element

/** AGP writes one result file per device, named after the device. */
private const val RESULT_FILE_PREFIX = "TEST-"

private fun resultFiles(resultsDir: File): List<File> {
    if (!resultsDir.isDirectory) return emptyList()
    return Files.walk(resultsDir.toPath()).use { files ->
        files.filter { Files.isRegularFile(it, LinkOption.NOFOLLOW_LINKS) }
            .map { it.toFile() }
            .filter { it.name.startsWith(RESULT_FILE_PREFIX) && it.extension == "xml" }
            .toList()
    }
}

/** Start with fresh reports and reject modes that emit test events without running the tests. */
fun prepareConnectedTests(resultsDir: File, logOnly: Boolean = false, listForOrchestrator: Boolean = false) {
    resultFiles(resultsDir).forEach { Files.delete(it.toPath()) }
    if (logOnly || listForOrchestrator) {
        throw GradleException("Connected tests must execute. Remove log=true or listTestsForOrchestrator=true.")
    }
}

/**
 * AGP can report success when the test application crashes before the first test or all tests are skipped.
 * Require completed tests on every device.
 */
fun requireConnectedTestsRan(resultsDir: File, requestedClasses: String? = null) {
    val results = resultFiles(resultsDir)
    if (results.isEmpty()) {
        throw GradleException("No instrumented test results were written to $resultsDir.")
    }
    val selected = requestedClasses.orEmpty().split(',').map(String::trim).filter(String::isNotEmpty).toSet()
    val incomplete = results.filterNot { completed(it, selected) }
        .map { it.nameWithoutExtension.removePrefix(RESULT_FILE_PREFIX) }
    if (incomplete.isNotEmpty()) {
        throw GradleException(
            "Missing, skipped, failed or unexpected instrumented tests on ${incomplete.joinToString()}. " +
                "Check the test filter, connected test reports and logcat for application startup errors.",
        )
    }
}

private fun completed(result: File, selected: Set<String>): Boolean {
    val suite = DocumentBuilderFactory.newInstance().apply {
        setFeature("http://apache.org/xml/features/disallow-doctype-decl", true)
    }.newDocumentBuilder().parse(result).documentElement
    val cases = suite.getElementsByTagName("testcase")
    if (cases.length == 0 || suite.getAttribute("tests").toIntOrNull() != cases.length) return false
    if (listOf("failures", "errors", "skipped").any { suite.getAttribute(it).ifEmpty { "0" } != "0" }) return false
    if (listOf("failure", "error", "skipped").any { suite.getElementsByTagName(it).length > 0 }) return false

    // A passing smoke test cannot stand in for a selected lifecycle method on any device.
    val methods = mutableSetOf<String>()
    val classes = mutableSetOf<String>()
    for (index in 0 until cases.length) {
        val case = cases.item(index) as Element
        val owner = case.getAttribute("classname")
        val name = case.getAttribute("name")
        if (owner.isBlank() || name.isBlank() || !methods.add("$owner#$name")) return false
        classes += owner
    }
    if (selected.isEmpty()) return true
    return selected.all { it in methods || it in classes } &&
        methods.all { it in selected || it.substringBefore('#') in selected }
}
