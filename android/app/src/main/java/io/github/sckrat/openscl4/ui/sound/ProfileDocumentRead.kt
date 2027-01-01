package io.github.sckrat.openscl4.ui.sound

import java.io.ByteArrayOutputStream
import java.io.IOException
import java.io.InputStream
import java.nio.ByteBuffer
import java.nio.charset.CharacterCodingException
import java.nio.charset.CodingErrorAction

private const val MAX_IMPORT_BYTES = 1024 * 1024

internal sealed interface ProfileDocumentRead {
    data class Text(val text: String) : ProfileDocumentRead
    data object TooLarge : ProfileDocumentRead
    data object InvalidEncoding : ProfileDocumentRead
    data object Failed : ProfileDocumentRead
}

/** Reads the bounded document stream before any JSON parsing or profile preview. */
internal fun readProfileDocument(stream: InputStream): ProfileDocumentRead = try {
    val out = ByteArrayOutputStream()
    val buffer = ByteArray(8192)
    var tooLarge = false
    while (true) {
        val read = stream.read(buffer)
        if (read < 0) break
        if (out.size() + read > MAX_IMPORT_BYTES) {
            tooLarge = true
            break
        }
        out.write(buffer, 0, read)
    }
    if (tooLarge) {
        ProfileDocumentRead.TooLarge
    } else {
        // Unlike String(bytes, UTF_8), never replace malformed input with U+FFFD:
        // replacement could turn corrupt file bytes into a valid, different profile name.
        val text = Charsets.UTF_8.newDecoder()
            .onMalformedInput(CodingErrorAction.REPORT)
            .onUnmappableCharacter(CodingErrorAction.REPORT)
            .decode(ByteBuffer.wrap(out.toByteArray()))
            .toString()
        ProfileDocumentRead.Text(text)
    }
} catch (_: CharacterCodingException) {
    ProfileDocumentRead.InvalidEncoding
} catch (_: IOException) {
    ProfileDocumentRead.Failed
}
