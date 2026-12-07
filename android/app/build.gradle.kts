plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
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
        versionName = "0.5-rust-core"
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
    // libaras.so is built by cargo-ndk into src/main/jniLibs before Gradle runs.
    // jniLibs: libaras.so (cargo-ndk) + libaras_core.so (Go, built by CI). prebuilt/: libhev-socks5-tunnel.so.
    sourceSets.getByName("main").jniLibs.srcDirs("src/main/jniLibs", "src/main/prebuilt")
    // geoip.dat / geosite.dat are downloaded by CI into src/main/assets and copied to filesDir on first run.
    kotlinOptions { jvmTarget = "17" }
    compileOptions { sourceCompatibility = JavaVersion.VERSION_17; targetCompatibility = JavaVersion.VERSION_17 }
    packaging { jniLibs.keepDebugSymbols += "**/*.so" }
}

dependencies {
    implementation("com.journeyapps:zxing-android-embedded:4.3.0")
}
