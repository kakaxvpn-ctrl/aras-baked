plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
}

android {
    namespace = "com.aras.baked"
    compileSdk = 34

    defaultConfig {
        applicationId = "com.aras.baked"
        minSdk = 24
        targetSdk = 34
        versionCode = 2
        versionName = "0.2"
    }

    buildTypes {
        release {
            isMinifyEnabled = false
            // Debug-signed so the release APK installs directly: use it for the performance test.
            signingConfig = signingConfigs.getByName("debug")
        }
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    kotlinOptions {
        jvmTarget = "17"
    }
    // Frames are already JPEG: storing them uncompressed makes reads faster and the APK barely bigger.
    androidResources {
        noCompress += listOf("jpg", "png", "json", "ttf")
    }
}
