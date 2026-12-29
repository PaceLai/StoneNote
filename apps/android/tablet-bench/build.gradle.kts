plugins {
    alias(libs.plugins.android.application)
}

android {
    namespace = "com.pacelai.stonenote.bench"
    compileSdk { version = release(37) }

    defaultConfig {
        applicationId = "com.pacelai.stonenote.bench"
        minSdk = 37
        targetSdk = 37
        versionCode = 2
        versionName = "0.0.2"
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_11
        targetCompatibility = JavaVersion.VERSION_11
    }
}

dependencies {
    implementation(project(":android-runtime"))
    implementation(platform(libs.androidx.compose.bom))
    implementation(libs.androidx.core.ktx)
    implementation("androidx.collection:collection:1.5.0")
    implementation(libs.androidx.lifecycle.runtime.ktx)
    implementation("androidx.activity:activity:${libs.versions.activityCompose.get()}")
    testImplementation(libs.junit)
    androidTestImplementation(libs.androidx.junit)
    androidTestImplementation(libs.androidx.espresso.core)
}
