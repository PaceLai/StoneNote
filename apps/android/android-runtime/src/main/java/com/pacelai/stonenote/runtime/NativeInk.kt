package com.pacelai.stonenote.runtime

import android.view.Surface
import java.nio.ByteBuffer

internal object NativeInk {
    init { System.loadLibrary("stonenote_platform_android") }

    external fun formatName(): String
    external fun formatExtension(): String
    external fun formatMimeType(): String
    external fun formatVersion(): Long

    // On success the caller owns a nonnegative eventfd for this surface.
    external fun open(surface: Surface, w: Int, h: Int, density: Double): Int
    external fun info(): String
    external fun reset(): Int
    external fun edit(op: Int, argb: Int, width: Double, minWidth: Double, time: Long): Int
    external fun editInfo(buffer: ByteBuffer): Int
    external fun history(): Int
    external fun clipBegin(mode: Int, x: Double, y: Double): Int
    external fun clipPrepare(key: Int, buffer: ByteBuffer, length: Int): Int
    external fun clipCommit(key: Int): Int
    external fun captureFile(paged: Boolean, log: Boolean): Int
    external fun finishFile(paged: Boolean, key: Int): Int
    external fun installFile(key: Int, replace: Boolean): Int
    external fun transferFile(writing: Boolean, arg: Int, path: ByteBuffer, length: Int): Int
    external fun cleanupLog(path: ByteBuffer, length: Int, retire: Boolean): Int
    external fun insertMedia(key: Int, layout: Long, page: Int, mode: Int,
                             range: ByteBuffer, length: Int, time: Long): Int
    external fun fileKind(key: Int): Int
    external fun releaseFile(key: Int): Int
    external fun paper(op: Int, scope: Int, fields: ByteBuffer, time: Long): Int
    external fun pageInfo(buffer: ByteBuffer): Int
    external fun page(op: Int, layout: Long, index: Int, destination: Int,
                      width: Double, height: Double, time: Long): Int
    // -1 keeps the pen/benchmark format. Touch appends x/y float pairs for all fingers still down.
    external fun push(points: ByteBuffer, count: Int, device: Int, pointer: Int,
                      contacts: Int = -1, slop: Int = 0): Int
    external fun cancel(device: Int, all: Boolean): Int
    // -1 error, 0 retry, otherwise presented. Bits 1..3 indicate another
    // upload frame, worker pending and incomplete media. Bits 4+ are bytes.
    const val MORE_UPLOADS = 2
    const val WAITING = 4
    const val INCOMPLETE = 8
    external fun draw(): Int
    external fun close()
}

/** Read the shared descriptor once, without opening a canvas or exposing a session. */
object DocumentFormat {
    val name = NativeInk.formatName()
    val extension = NativeInk.formatExtension()
    val mimeType = NativeInk.formatMimeType()
    val version = NativeInk.formatVersion()
}
