package io.github.sckrat.openscl4.ui.sound

import java.io.File
import java.io.IOException
import java.io.InputStream
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

class ProfileDocumentTest {
    @get:Rule
    val temporaryFolder = TemporaryFolder()

    @Test
    fun readsCyrillicFromAnArbitrarilyNamedFileWithoutSubstitutingCharacters() {
        val reference = requireNotNull(javaClass.getResource("/profile_exchange.json")).readText()
        val document = temporaryFolder.newFile("profiles.backup")
        document.writeText(reference, Charsets.UTF_8)
        assertEquals(ProfileDocumentRead.Text(reference), readFile(document))
    }

    @Test
    fun malformedUtf8InAQuotedProfileNameNeverReachesTheTextPreview() {
        val document = temporaryFolder.newFile("profiles.backup")
        document.writeBytes(
            """[{"name":"bad""".toByteArray(Charsets.UTF_8) +
                byteArrayOf(0xFF.toByte()) +
                """name","volumeAdjustments":[0.0,0.0,0.0,0.0,0.0,0.0,0.0,0.0]}]""".toByteArray(Charsets.UTF_8),
        )
        assertEquals(ProfileDocumentRead.InvalidEncoding, readFile(document))
    }

    @Test
    fun aCorruptSecondRowRejectsTheWholeDocumentBeforeAnyValidRowCanBeImported() {
        val document = temporaryFolder.newFile("profiles.backup")
        val prefix = """[{"name":"В дороге","volumeAdjustments":[1.0,0.0,0.0,0.0,0.0,0.0,0.0,0.0]},{"name":""""
        val suffix = """","volumeAdjustments":[0.0,0.0,0.0,0.0,0.0,0.0,0.0,0.0]}]"""
        document.writeBytes(
            prefix.toByteArray(Charsets.UTF_8) + byteArrayOf(0xFF.toByte()) + suffix.toByteArray(Charsets.UTF_8),
        )
        assertEquals(ProfileDocumentRead.InvalidEncoding, readFile(document))
    }

    @Test
    fun anActualReplacementCharacterIsValidUtf8AndPreserved() {
        val document = temporaryFolder.newFile("profiles.backup")
        val text = """[{"name":"�","volumeAdjustments":[0.0]}]"""
        document.writeText(text, Charsets.UTF_8)
        assertEquals(ProfileDocumentRead.Text(text), readFile(document))
    }

    @Test
    fun documentSizeLimitIsStillMeasuredInInputBytes() {
        val document = temporaryFolder.newFile("profiles.backup")
        document.writeBytes(ByteArray(1024 * 1024) { 0x61 })
        assertEquals(ProfileDocumentRead.Text("a".repeat(1024 * 1024)), readFile(document))
        document.writeBytes(ByteArray(1024 * 1024 + 1))
        assertEquals(ProfileDocumentRead.TooLarge, readFile(document))
    }

    @Test
    fun aReadErrorIsNotReportedAsInvalidEncoding() {
        val stream = object : InputStream() {
            override fun read(): Int = throw IOException("test read error")
        }
        assertEquals(ProfileDocumentRead.Failed, readProfileDocument(stream))
    }

    private fun readFile(file: File): ProfileDocumentRead = file.inputStream().use(::readProfileDocument)
}
