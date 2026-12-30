plugins {
    id("com.android.library")
}

android {
    namespace = "com.pacelai.stonenote.runtime"
    ndkVersion = "30.0.16248370"
    compileSdk { version = release(37) }

    defaultConfig {
        minSdk = 37
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_11
        targetCompatibility = JavaVersion.VERSION_11
    }

    sourceSets["main"].jniLibs.srcDir(layout.buildDirectory.dir("generated/native").get().asFile)
}

val nativeInk by tasks.registering(Exec::class) {
    val repo = rootProject.projectDir.resolve("../..").canonicalFile
    val dest = layout.buildDirectory.dir("generated/native").get().asFile
    workingDir(repo)
    inputs.files(repo.resolve("Cargo.lock"), repo.resolve("Cargo.toml"))
    inputs.dir(repo.resolve("third-party/hayro"))
    listOf("platform-android", "ink", "core", "session", "media", "clipboard", "render").forEach {
        inputs.dir(repo.resolve("crates/$it"))
    }
    outputs.dir(dest)
    environment("ANDROID_NDK_HOME", androidComponents.sdkComponents.ndkDirectory.get().asFile)
    commandLine(
        "cargo", "ndk", "-t", "arm64-v8a", "-t", "x86_64", "-P", "37",
        "-o", dest, "build", "--locked", "--release", "-p", "stonenote-platform-android"
    )
}
tasks.named("preBuild").configure { dependsOn(nativeInk) }
