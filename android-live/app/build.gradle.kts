plugins {
    id("com.android.application")
}

android {
    namespace = "com.aras.live"
    compileSdk = 34

    defaultConfig {
        applicationId = "com.aras.live"
        minSdk = 26
        targetSdk = 34
        versionCode = 3
        versionName = "0.3-live"
        ndk { abiFilters += listOf("arm64-v8a") }
    }

    buildTypes {
        release {
            isMinifyEnabled = false
            // Debug-signed so the release APK installs directly.
            signingConfig = signingConfigs.getByName("debug")
        }
    }
    // libaras_demo.so is built by cargo-ndk into src/main/jniLibs before Gradle runs.
    sourceSets.getByName("main").jniLibs.srcDir("src/main/jniLibs")
    packaging { jniLibs.keepDebugSymbols += "**/*.so" }
}
