package com.pacelai.stonenote

import com.pacelai.stonenote.runtime.DocumentFormat
import org.junit.Assert.assertEquals
import org.junit.Test

class DocumentFormatTest {
    @Test fun pickerReadsNativeFormatWithoutASurface() {
        assertEquals("StoneNote", DocumentFormat.name)
        assertEquals("stonenote", DocumentFormat.extension)
        assertEquals("application/vnd.stonenote", DocumentFormat.mimeType)
        assertEquals(4L, DocumentFormat.version)
        assertEquals("图.1.stonenote", noteFileName.suggested("图.1.STONENOTE.bin"))
        assertEquals("StoneNote.stonenote", noteFileName.suggested(".bin"))
    }
}
