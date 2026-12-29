package com.pacelai.stonenote

import com.pacelai.stonenote.runtime.DocumentFormat

internal val noteFileName by lazy { NoteFileName(DocumentFormat.name, DocumentFormat.extension) }

/** Android picker naming policy. "bin" is a legacy provider suffix. */
internal class NoteFileName(private val formatName: String, extension: String) {
    val suffix = ".$extension"

    // Some pickers insert a collision counter before an added .bin suffix.
    private val suffixes = Regex("""(?i)(?:\.(?:${Regex.escape(extension)}|bin))+(?: (\(\d+\))\.bin)?$""")

    fun suggested(name: String): String {
        val trimmed = name.trimEnd(' ', '.')
        val stem = suffixes.replace(trimmed) { match ->
            match.groups[1]?.let { " ${it.value}" }.orEmpty()
        }
        return stem.ifBlank { formatName } + suffix
    }

    fun candidates(name: String): List<String> {
        val desired = suggested(name)
        val stem = desired.removeSuffix(suffix)
        return listOf(desired, "$stem (1)$suffix", "$stem (2)$suffix")
    }
}
