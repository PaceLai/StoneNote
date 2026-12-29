package com.pacelai.stonenote.runtime

import android.view.Surface
import java.nio.ByteBuffer

internal object NativeInk {
    init { System.loadLibrary("stonenote_platform_android") }

    external fun formatName(): String
    external fun formatExtension(): String
    external fun formatMimeType(): String
    external fun formatVersion(): Long

    external fun open(surface: Surface, w: Int, h: Int, density: Double): Int
    external fun info(): String
    external fun reset(): Int
    external fun edit(op: Int, argb: Int, width: Double, time: Long): Int
    external fun history(): Int
    external fun captureFile(paged: Boolean, log: Boolean): Int
    external fun finishFile(paged: Boolean, key: Int): Int
    external fun installFile(key: Int, replace: Boolean): Int
    external fun transferFile(writing: Boolean, arg: Int, path: ByteBuffer, length: Int): Int
    external fun fileKind(key: Int): Int
    external fun releaseFile(key: Int): Int
    external fun pageInfo(buffer: ByteBuffer): Int
    external fun page(op: Int, layout: Long, index: Int, destination: Int,
                      width: Double, height: Double, time: Long): Int
    external fun navigate(time: Long, x: Float, y: Float, nextX: Float, nextY: Float, scale: Double): Int
    external fun push(points: ByteBuffer, count: Int, device: Int, pointer: Int): Int
    external fun cancel(device: Int, all: Boolean): Int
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
