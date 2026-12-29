package com.pacelai.stonenote

import org.junit.Assert.assertEquals
import org.junit.Test

class NoteFileNameTest {
    private val names = NoteFileName("StoneNote", "stonenote")

    @Test fun pickerRulesDependOnTheSuppliedFormat() {
        val alternate = NoteFileName("Example", "test+note")
        assertEquals("Example.test+note", alternate.suggested(".bin"))
        assertEquals("图.test+note", alternate.suggested("图.TEST+NOTE.bin"))
        assertEquals("图.testtnote.test+note", alternate.suggested("图.testtnote"))
    }

    @Test fun duplicateNamesKeepOneExtension() {
        assertEquals(listOf("笔记.stonenote", "笔记 (1).stonenote", "笔记 (2).stonenote"),
            names.candidates("笔记.stonenote.bin"))
    }

    @Test fun normalizesPickerAndLegacyNamesWithoutLosingTheTitle() {
        for (name in listOf("第1章.复习", "第1章.复习.bin", "第1章.复习.stonenote.bin",
            "第1章.复习.STONENOTE", "第1章.复习.stonenote.stonenote", "第1章.复习.BIN.bin")) {
            assertEquals("第1章.复习.stonenote", names.suggested(name))
        }
        assertEquals("讲义 (2).stonenote", names.suggested("讲义.stonenote (2).bin"))
        assertEquals("讲义 (2).stonenote", names.suggested("讲义 (2).bin"))
        assertEquals("StoneNote.stonenote", names.suggested(".bin"))
    }
}
