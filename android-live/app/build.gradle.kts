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
        // always increasing, so a new build installs over the old one
        versionCode = 100 + (System.getenv("GITHUB_RUN_NUMBER") ?: "0").toInt()
        versionName = "0.4-live"
        ndk { abiFilters += listOf("arm64-v8a") }
    }

    signingConfigs {
        // A fixed test key (not a secret): every build is signed the same, so updates install over the old one.
        create("aras") {
            storeFile = file("../aras-test.jks")
            storePassword = "arastest123"
            keyAlias = "aras"
            keyPassword = "arastest123"
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = false
            signingConfig = signingConfigs.getByName("aras")
        }
    }
    // libaras_demo.so is built by cargo-ndk into src/main/jniLibs before Gradle runs.
    sourceSets.getByName("main").jniLibs.srcDir("src/main/jniLibs")
    packaging { jniLibs.keepDebugSymbols += "**/*.so" }
}
